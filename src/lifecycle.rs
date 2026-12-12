//! Revalidate the selected implementation when its compiled version changes.
//! Preserve the previous active definition for inspection and rollback.
use crate::engine::{Error, Project, Result, Revision, require};
use crate::procedure::Count;
use rusqlite::params;
use serde_json::{Value, json};

pub(crate) const NATIVE: &str = "text-v1";

pub(crate) fn valid(name: &str, r: &Revision) -> Result<bool> {
    let op: Count = serde_json::from_value(r.body.get("op").cloned().unwrap_or_default())?;
    let shape = r.body.get("shape");
    let valid_shape = if let Some(s) = shape {
        let nodes = s
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or(Error::Invalid("invalid plan"))?;
        let filter = s
            .get("filter")
            .and_then(Value::as_bool)
            .ok_or(Error::Invalid("missing filter"))?;
        let kind = match (filter, nodes.len()) {
            (true, 1) if op == Count::Lines => "matching-",
            (false, 1) => "",
            (false, 2) => "total-",
            _ => return Ok(false),
        };
        name == format!("count-{kind}{}", op.word())
            && s.get("schema") == Some(&json!(1))
            && s.get("combine") == Some(&json!("sum"))
            && nodes
                .iter()
                .enumerate()
                .all(|(i, node)| *node == json!({"read":i,"reduce":op}))
    } else {
        name == format!("count-{}", op.word())
    };
    let current = r.status != "optimized" || r.body.get("implementation") == Some(&json!(NATIVE));
    Ok(current && valid_shape && crate::synthesis::supported(&r.body))
}

impl Project<'_> {
    pub(crate) fn check_action(&self, name: &str, r: &Revision) -> Result<Value> {
        require(
            matches!(r.status.as_str(), "active" | "optimized"),
            "two distinct verified observations required",
        )?;
        let passed = valid(name, r).unwrap_or(false) && crate::optimize::conforms(&r.body)?;
        if passed {
            return Ok(json!({"name":name,"status":r.status,"revision":r.id,"verified":true}));
        }
        let id = self.publish(name, "quarantined", &r.body, "verification")?;
        Ok(json!({"name":name,"status":"quarantined","revision":id,"verified":false}))
    }

    pub(crate) fn archive(&self, v: &Value) -> Result<Value> {
        let days = v
            .get("days")
            .and_then(Value::as_i64)
            .filter(|n| (1..=3650).contains(n))
            .ok_or(Error::Invalid("choose 1 to 3650 days"))?;
        let mut stmt=self.db.prepare("SELECT r.id FROM heads h JOIN revisions r ON r.id=h.rev
            WHERE h.scope=?1 AND r.status IN ('active','candidate','optimized')
            AND NOT coalesce(json_extract(r.body,'$.pinned'),0)
            AND coalesce((SELECT max(created) FROM runs u WHERE u.scope=h.scope AND u.rev=h.rev AND outcome='ok'),r.created)
            < unixepoch()-?2 ORDER BY r.id LIMIT 32")?;
        let ids = stmt
            .query_map(params![self.scope, days.saturating_mul(86400)], |r| {
                r.get::<_, i64>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut changes = Vec::new();
        for rev in ids {
            let (name, r) = self.current(rev)?;
            let id = self.publish(&name, "archived", &r.body, "maintenance")?;
            changes.push(json!({"name":name,"revision":id}));
        }
        Ok(json!({"archived":changes}))
    }
}

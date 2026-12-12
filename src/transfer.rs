//! Only the selected definition crosses a channel. The digest detects damage,
//! sender authentication and authorization belong to the host transport.
use crate::engine::{Error, Project, Result, head, require, string};
use crate::knowledge::{self, key, revision};
use crate::procedure::Count;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    version: u8,
    channel: String,
    name: String,
    kind: String,
    content: String,
    digest: String,
}

impl Bundle {
    fn digest(&self) -> Result<String> {
        let data = serde_json::to_vec(&(
            self.version,
            &self.channel,
            &self.name,
            &self.kind,
            &self.content,
        ))?;
        Ok(blake3::hash(&data).to_hex().to_string())
    }

    fn checked(&self) -> Result<Value> {
        require(
            key(&self.channel) && self.version == 1,
            "invalid channel or version",
        )?;
        if self.kind == "action" {
            let op: Count = serde_json::from_value(json!(self.content))?;
            require(
                self.name == format!("count-{}", op.word()),
                "invalid action",
            )?;
            return Ok(json!({"op":op,"slot":"project_text","samples":[]}));
        }
        let (kind, leaf) = self
            .name
            .split_once('/')
            .ok_or(Error::Invalid("invalid key"))?;
        require(
            kind == self.kind && matches!(kind, "skill" | "fact" | "preference"),
            "private record",
        )?;
        knowledge::validate(kind, leaf, &self.content)?;
        Ok(json!({"kind":kind,"content":self.content,"confidence":"reviewed"}))
    }
}

fn fields(body: &Value) -> Result<(&str, &str)> {
    if let Some(op) = body.get("op").and_then(Value::as_str) {
        return Ok(("action", op));
    }
    Ok((string(body, "kind")?, string(body, "content")?))
}

impl Project<'_> {
    pub(crate) fn export(&self, v: &Value) -> Result<Value> {
        let (name, r) = self.current(revision(v)?)?;
        require(
            name == string(v, "name")? && matches!(r.status.as_str(), "active" | "optimized"),
            "expected current active record",
        )?;
        require(
            r.body.get("dependency").is_none()
                && r.body
                    .get("expires")
                    .and_then(Value::as_i64)
                    .unwrap_or_default()
                    == 0,
            "local dependencies or expiry",
        )?;
        let (kind, content) = fields(&r.body)?;
        let mut b = Bundle {
            version: 1,
            channel: string(v, "channel")?.to_owned(),
            name,
            kind: kind.to_owned(),
            content: content.to_owned(),
            digest: String::new(),
        };
        b.checked()?;
        b.digest = b.digest()?;
        Ok(json!({"bundle":b}))
    }

    pub(crate) fn import(&self, v: &Value) -> Result<Value> {
        let b: Bundle = serde_json::from_value(v.get("bundle").cloned().unwrap_or_default())?;
        require(
            b.channel == string(v, "channel")? && b.digest == b.digest()?,
            "channel or digest mismatch",
        )?;
        let body = b.checked()?;
        if let Some(r) = head(self.db, self.scope, &b.name)? {
            require(fields(&r.body)? == fields(&body)?, "record conflict")?;
            return Ok(json!({"name":b.name,"status":r.status,"revision":r.id,"duplicate":true}));
        }
        let id = self.publish(&b.name, "staged", &body, "import")?;
        Ok(json!({"name":b.name,"status":"staged","revision":id,"duplicate":false}))
    }
}

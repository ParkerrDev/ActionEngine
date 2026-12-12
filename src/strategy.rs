//! Scope candidate retrieval before ranking. The fallback is advice only.
//! A suggestion never starts a model or supplies a host permission.
use crate::engine::{Project, Result, require, string};
use serde_json::{Value, json};
use std::collections::BTreeMap;

// The host orders permitted fallbacks by its own latency and price estimates.
// Listing a strategy in the order never makes that provider available.
fn model_hint(v: &Value) -> Result<(&'static str, &'static str)> {
    let default = json!(["small_model", "agent"]);
    let order = v
        .get("model_order")
        .unwrap_or(&default)
        .as_array()
        .ok_or(crate::engine::Error::Invalid("expected model order"))?;
    require(
        order.len() <= 2
            && order
                .iter()
                .all(|key| matches!(key.as_str(), Some("small_model" | "agent")))
            && (order.len() < 2 || order.first() != order.last()),
        "invalid model order",
    )?;
    for key in order {
        match key.as_str() {
            Some("agent") if v.get("agent") == Some(&Value::Bool(true)) => {
                return Ok((
                    "agent",
                    "The host prefers its full agent. Confirm before sending.",
                ));
            }
            Some("small_model") if v.get("small_model") == Some(&Value::Bool(true)) => {
                return Ok((
                    "small_model",
                    "The host offers a small model. Confirm before sending.",
                ));
            }
            _ => {}
        }
    }
    Ok(("ask", "No verified procedure matches. Clarify the request."))
}

impl Project<'_> {
    pub(crate) fn suggest(&self, v: &Value) -> Result<Value> {
        let text = string(v, "text")?;
        if let Ok(plan) = self.route(v, false) {
            return Ok(plan);
        }
        require(text.len() <= 256, "shorten search")?;
        let skills = self.search(v, "skills")?;
        let choices = skills
            .get("skills")
            .and_then(Value::as_array)
            .map_or(&[] as &[Value], Vec::as_slice);
        let (strategy, why) = match choices {
            [..] if choices.len() > 1 => ("ask", "Several reviewed skills match. Choose one."),
            [_] => (
                "skill",
                "One reviewed skill matches. Inspect its instructions first.",
            ),
            _ => model_hint(v)?,
        };
        if let [skill] = choices
            && let Some(plan) = self.partial(skill)?
        {
            return Ok(plan);
        }
        Ok(
            json!({"strategy":strategy,"reason":why,"inference":0,"permissions":[],
            "choices":choices.iter().map(|r|r.get("name")).collect::<Vec<_>>(),"fallback":"ask"}),
        )
    }

    // A reviewed skill can rely on an exact, current action but still need
    // judgment. Supply references only. A host must gather inputs and preview
    // a separately authorized request before doing any work.
    fn partial(&self, skill: &Value) -> Result<Option<Value>> {
        let (name, record) = self.current(crate::knowledge::revision(skill)?)?;
        let Some(dep) = record.body.get("dependency").and_then(Value::as_i64) else {
            return Ok(None);
        };
        let (action, r) = self.current(dep)?;
        require(
            matches!(r.status.as_str(), "active" | "optimized")
                && crate::lifecycle::valid(&action, &r)?,
            "skill dependency is stale",
        )?;
        Ok(Some(
            json!({"strategy":"partial_plan","reason":"A reviewed skill depends on a verified action. Inspect the skill and confirm the inputs first.",
            "skill":name,"skill_revision":record.id,"action":action,"revision":r.id,
            "permissions":["project.read"],"inference":0,"fallback":"ask","requires_review":true}),
        ))
    }

    pub(crate) fn mine(&self) -> Result<Value> {
        // Consecutive verified uses only. Interruptions and intervening
        // corrections, unknown outcomes or stale revisions break a sequence.
        let mut stmt = self.db.prepare(
            "SELECT h.name FROM runs u
            LEFT JOIN heads h ON h.scope=u.scope AND h.rev=u.rev AND u.outcome='ok'
            WHERE u.scope=? ORDER BY u.id DESC LIMIT 1024",
        )?;
        let mut history = stmt
            .query_map([self.scope], |r| r.get::<_, Option<String>>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        history.reverse();
        let mut matches = BTreeMap::new();
        for size in 2..=4 {
            for (i, window) in history.windows(size).enumerate() {
                let Some(words) = window.iter().cloned().collect::<Option<Vec<_>>>() else {
                    continue;
                };
                if words.iter().all(|w| Some(w) == words.first()) {
                    continue;
                }
                let (support, end) = matches.entry(words).or_insert((0usize, 0usize));
                if *end <= i {
                    *support = support.saturating_add(1);
                    *end = i.saturating_add(size);
                }
            }
        }
        let mut repeated = matches
            .into_iter()
            .filter(|(_, (n, _))| *n >= 2)
            .collect::<Vec<_>>();
        repeated.sort_by_key(|(words, (n, _))| std::cmp::Reverse(n.saturating_mul(words.len())));
        let sequences=repeated.into_iter().take(8).map(|(steps,(support,_))|
            json!({"actions":steps,"support":support,"status":"candidate","requires_review":true})).collect::<Vec<_>>();
        Ok(json!({"sequences":sequences,"runs_examined":history.len()}))
    }
}

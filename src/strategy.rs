//! Scope candidate retrieval before ranking. The fallback is advice only.
//! A suggestion never starts a model or supplies a host permission.
use crate::engine::{Project, Result, require, string};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
            .map(Vec::as_slice)
            .unwrap_or_default();
        let (strategy, why) = match choices {
            [..] if choices.len() > 1 => ("ask", "Several reviewed skills match. Choose one."),
            [_] => (
                "skill",
                "One reviewed skill matches. Inspect its instructions first.",
            ),
            _ if v.get("small_model") == Some(&json!(true)) => (
                "small_model",
                "The host offers a cheaper model. Confirm before sending.",
            ),
            _ if v.get("agent") == Some(&json!(true)) => (
                "agent",
                "No verified procedure matches. Request host approval.",
            ),
            _ => ("ask", "No verified procedure matches. Clarify the request."),
        };
        Ok(
            json!({"strategy":strategy,"reason":why,"inference":0,"permissions":[],
            "choices":choices.iter().map(|r|r.get("name")).collect::<Vec<_>>(),"fallback":"ask"}),
        )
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

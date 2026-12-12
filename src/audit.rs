//! Outcome accounting contains no request text, path, output or model identity.
use crate::engine::{Error, Project, Result};
use rusqlite::params;
use serde_json::{Value, json};
use std::time::Instant;

impl Project<'_> {
    pub(crate) fn audit(&self, v: &Value, result: &Result<Value>, start: Instant) -> Result<()> {
        let op = v.get("op").and_then(Value::as_str).unwrap_or_default();
        if !matches!(op, "run" | "observe" | "correct" | "optimize" | "feedback")
            || v.get("consent") != Some(&json!(true))
        {
            return Ok(());
        }
        let elapsed = i64::try_from(start.elapsed().as_micros()).unwrap_or(i64::MAX);
        let rev = result
            .as_ref()
            .ok()
            .and_then(|r| r.get("revision"))
            .and_then(Value::as_i64);
        let outcome = match result {
            Ok(_) if op == "run" => "ok",
            Ok(_) if op == "feedback" => match v.get("outcome").and_then(Value::as_str) {
                Some("cancelled") => "cancelled",
                Some("failure") => "failure",
                _ => "unknown",
            },
            Ok(_) => op,
            Err(Error::Io(_)) => "unavailable",
            Err(Error::Invalid("verification failed")) => "rejected",
            Err(_) => "unmatched",
        };
        self.db.execute(
            "INSERT INTO runs(scope,rev,outcome,micros) VALUES(?,?,?,?)",
            params![self.scope, rev, outcome, elapsed],
        )?;
        self.record_usage(v, op)
    }

    pub(crate) fn stats(&self) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT outcome,count(*),sum(micros) FROM runs WHERE scope=? GROUP BY outcome",
        )?;
        let mut out = json!({});
        let mut micros = 0_i64;
        for row in stmt.query_map([self.scope], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (key, n, time) = row?;
            crate::util::put(&mut out, &key, json!(n));
            micros = micros.saturating_add(time);
        }
        let count = |k: &str| out.get(k).and_then(Value::as_i64).unwrap_or_default();
        let runs = count("ok")
            .saturating_add(count("unavailable"))
            .saturating_add(count("unmatched"));
        Ok(
            json!({"successful":count("ok"),"runs":runs,"outcomes":out,"micros":micros,"host_usage":self.usage()?}),
        )
    }
}

//! Host reported counters are optional and never influence verification.
use crate::engine::{Project, Result, require};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Usage {
    input_tokens: u32,
    output_tokens: u32,
    latency_ms: u32,
    cost_micros: Option<u32>,
}

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS host_usage (
    run INTEGER PRIMARY KEY REFERENCES runs(id),input_tokens INTEGER NOT NULL,
    output_tokens INTEGER NOT NULL,latency_ms INTEGER NOT NULL,cost_micros INTEGER)";

impl Project<'_> {
    pub(crate) fn record_usage(&self, v: &Value, op: &str) -> Result<()> {
        let Some(raw) = v.get("usage") else {
            return Ok(());
        };
        require(
            matches!(op, "observe" | "feedback"),
            "host usage only applies to observations and feedback",
        )?;
        let u: Usage = serde_json::from_value(raw.clone())?;
        self.db.execute(
            "INSERT INTO host_usage VALUES(?,?,?,?,?)",
            params![
                self.db.last_insert_rowid(),
                u.input_tokens,
                u.output_tokens,
                u.latency_ms,
                u.cost_micros
            ],
        )?;
        Ok(())
    }

    pub(crate) fn usage(&self) -> Result<Value> {
        Ok(self.db.query_row("SELECT count(*),sum(input_tokens),sum(output_tokens),sum(latency_ms),
            count(cost_micros),sum(cost_micros) FROM host_usage u JOIN runs r ON r.id=u.run WHERE r.scope=?",
            [self.scope],|r|Ok(json!({"reported_runs":r.get::<_,i64>(0)?,
                "input_tokens":r.get::<_,Option<i64>>(1)?,"output_tokens":r.get::<_,Option<i64>>(2)?,
                "latency_ms":r.get::<_,Option<i64>>(3)?,"priced_runs":r.get::<_,i64>(4)?,
                "cost_micros":r.get::<_,Option<i64>>(5)?})))?)
    }
}

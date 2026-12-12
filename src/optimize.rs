//! Compare equivalent reducers on fresh inputs. Commit a new revision only
//! when both the reference checks and a conservative paired timing test pass.
use crate::engine::{Error, Project, Result, require};
use crate::knowledge::revision;
use crate::procedure::Count;
use serde_json::{Value, json};
use std::hint::black_box;
use std::time::Instant;

const FIXTURES: [&str; 10] = [
    "",
    "a",
    "\n",
    "\r\n",
    "a\n\n",
    "a\rb",
    "ç\nβ",
    "☕  ✓",
    "\t  word\n",
    "one\u{2003}two\n",
];

pub(crate) fn conforms(body: &Value) -> Result<bool> {
    let op: Count = serde_json::from_value(body.get("op").cloned().unwrap_or_default())?;
    Ok(FIXTURES.iter().all(|text| op.apply(text) == op.check(text)))
}

fn timed(op: impl Fn(&str) -> usize, data: &str) -> u128 {
    let start = Instant::now();
    for _ in 0..32 {
        black_box(op(black_box(data)));
    }
    start.elapsed().as_nanos()
}

fn compare(op: Count, proposed: impl Fn(&str) -> usize) -> Result<(u128, u128, bool)> {
    let mut baseline = Vec::new();
    let mut candidate = Vec::new();
    for input in FIXTURES {
        require(
            proposed(input) == op.check(input),
            "counterexample rejects optimization",
        )?;
    }
    let mut wins = 0usize;
    for i in 0..9usize {
        let data = format!("{i} first\tsecond\nthird   é\r\n").repeat(512);
        require(
            proposed(&data) == op.check(&data),
            "held-out result differs",
        )?;
        let slow = || timed(|s| op.check(s), &data);
        let fast = || timed(&proposed, &data);
        let (a, b) = if i.is_multiple_of(2) {
            (slow(), fast())
        } else {
            let b = fast();
            (slow(), b)
        };
        if b < a {
            wins = wins.saturating_add(1);
        }
        baseline.push(a);
        candidate.push(b);
    }
    baseline.sort_unstable();
    candidate.sort_unstable();
    let a = *baseline.get(4).ok_or(Error::Invalid("missing baseline"))?;
    let b = *candidate
        .get(4)
        .ok_or(Error::Invalid("missing measurement"))?;
    Ok((
        a,
        b,
        wins >= 7 && b.saturating_mul(10) < a.saturating_mul(9),
    ))
}

impl Project<'_> {
    pub(crate) fn optimize(&self, v: &Value) -> Result<Value> {
        let (name, r) = self.current(revision(v)?)?;
        require(
            r.status == "active" && crate::lifecycle::valid(&name, &r)?,
            "expected active procedure",
        )?;
        require(
            r.body.pointer("/shape/filter") != Some(&json!(true)),
            "no equivalent native filter",
        )?;
        let op: Count = serde_json::from_value(r.body.get("op").cloned().unwrap_or_default())?;
        let (before, after, promote) = compare(op, |s| op.apply(s))?;
        let mut body = r.body;
        crate::util::put(&mut body, "implementation", json!(crate::lifecycle::NATIVE));
        let data =
            json!({"paired_trials":9,"reference_ns":before,"candidate_ns":after,"edge_cases":10});
        crate::util::put(&mut body, "measurement", data.clone());
        let id = if promote {
            self.publish(&name, "optimized", &body, "local-benchmark")?
        } else {
            r.id
        };
        Ok(json!({"name":name,"revision":id,"promoted":promote,"measurement":data}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_final_line_is_a_counterexample() {
        assert!(compare(Count::Lines, |s| s.matches('\n').count()).is_err());
    }
}

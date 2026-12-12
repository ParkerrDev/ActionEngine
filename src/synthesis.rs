//! Learn the structure of a verified file reduction. Arguments vary, the
//! reduction and its data dependencies must agree on every example.
use crate::engine::{Error, Result, require};
use crate::procedure::{self, Count, Step};
use serde_json::{Value, json};
use std::fs::File;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub steps: Vec<Step>,
    filter: Option<String>,
    op: Count,
}

impl Task {
    /// A fixed grammar prevents a fuzzy discovery hit from becoming a read.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > 2400 || text.chars().any(char::is_control) {
            return None;
        }
        if let Some(step) = procedure::parse(text) {
            return Some(Self {
                op: step.op,
                steps: vec![step],
                filter: None,
            });
        }
        let words: Vec<_> = text
            .trim()
            .trim_end_matches('?')
            .split_whitespace()
            .collect();
        let (op, paths, filter) = match words.as_slice() {
            ["total", op, "in", a, "and", b] | ["how", "many", op, "across", a, "and", b] => {
                (*op, vec![*a, *b], None)
            }
            ["count", "lines", "containing", needle, "in", file]
            | ["how", "many", "lines", "contain", needle, "in", file]
                if crate::knowledge::key(needle) =>
            {
                ("lines", vec![*file], Some((*needle).to_owned()))
            }
            _ => return None,
        };
        let steps = paths
            .iter()
            .map(|path| procedure::parse(&format!("count {op} in {path}")))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            op: steps.first()?.op,
            steps,
            filter,
        })
    }

    #[must_use]
    pub fn name(&self) -> String {
        let kind = if self.filter.is_some() {
            "matching-"
        } else if self.steps.len() > 1 {
            "total-"
        } else {
            ""
        };
        format!("count-{kind}{}", self.op.word())
    }

    pub(crate) fn shape(&self) -> Value {
        let mut nodes = Vec::new();
        for (i, step) in self.steps.iter().enumerate() {
            nodes.push(json!({"read":i,"reduce":step.op}));
        }
        json!({"nodes":nodes,"filter":self.filter.is_some(),"combine":"sum","schema":1})
    }

    pub(crate) fn evidence(&self) -> Result<Vec<String>> {
        let mut fields = self
            .steps
            .iter()
            .map(|s| s.path.as_str())
            .collect::<Vec<_>>();
        if let Some(term) = &self.filter {
            fields.push(term);
        }
        require((1..=2).contains(&fields.len()), "invalid slots")?;
        Ok(fields
            .iter()
            .map(|s| blake3::hash(s.as_bytes()).to_hex().to_string())
            .collect())
    }

    fn reduce(&self, data: &str, native: bool) -> usize {
        match (&self.filter, native) {
            (Some(term), true) => data.lines().filter(|line| line.contains(term)).count(),
            (Some(term), false) => data
                .split_terminator('\n')
                .filter(|s| {
                    s.as_bytes()
                        .windows(term.len())
                        .any(|part| part == term.as_bytes())
                })
                .count(),
            (None, true) => self.op.apply(data),
            (None, false) => self.op.check(data),
        }
    }

    /// Read a pinned project file once per path, even for a repeated slot.
    /// Cached data lasts only for this call.
    pub(crate) fn evaluate(&self, root: &File, native: bool, check: bool) -> Result<usize> {
        let mut total = 0usize;
        let mut cache = None;
        for step in &self.steps {
            let n = match cache {
                Some((path, n)) if path == &step.path => n,
                _ => {
                    let data = procedure::project_text_at(root, &step.path)?;
                    let n = self.reduce(&data, native);
                    if check {
                        require(n == self.reduce(&data, !native), "verification failed")?;
                    }
                    cache = Some((&step.path, n));
                    n
                }
            };
            total = total
                .checked_add(n)
                .ok_or(Error::Invalid("count overflow"))?;
        }
        Ok(total)
    }

    pub(crate) fn verify(&self, root: &File, v: &Value) -> Result<()> {
        let steps: Vec<Step> = serde_json::from_value(v.get("steps").cloned().unwrap_or_default())?;
        let term = v.get("filter").and_then(Value::as_str);
        require(
            steps == self.steps && term == self.filter.as_deref(),
            "request and observed operation disagree",
        )?;
        let n = self.evaluate(root, false, true)?;
        require(
            crate::engine::string(v, "answer")?.trim() == n.to_string(),
            "verification failed",
        )
    }

    pub(crate) fn definition(&self, old: Option<&Value>) -> Result<Value> {
        let shape = self.shape();
        require(
            old.and_then(|b| b.get("shape")).is_none_or(|s| *s == shape),
            "incompatible action schema",
        )?;
        let mut samples = old
            .and_then(|b| b.get("samples"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let evidence = self.evidence()?;
        // The original single-file database used a scalar digest per row.
        let sample = match evidence.as_slice() {
            [one] => json!(one),
            _ => json!(evidence),
        };
        if !samples.contains(&sample) && samples.len() < 16 {
            samples.push(sample);
        }
        Ok(json!({"op":self.op,"slot":"project_text","shape":shape,"samples":samples}))
    }
}

pub(crate) fn supported(body: &Value) -> bool {
    let Some(samples) = body.get("samples").and_then(Value::as_array) else {
        return false;
    };
    let Some(first) = samples.first() else {
        return false;
    };
    if first.is_string() {
        return samples.iter().any(|s| s != first);
    }
    first.as_array().is_some_and(|fields| {
        !fields.is_empty()
            && fields.iter().enumerate().all(|(i, f)| {
                samples
                    .iter()
                    .any(|s| s.get(i).is_some_and(|other| other != f))
            })
    })
}

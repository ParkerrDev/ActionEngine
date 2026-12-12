//! Host-owned composition of already resolved .act plans. Never deserialize
//! executable records from shared data. Preview the exact effects and have
//! the host authorize the complete batch before dispatching its first step.
use crate::{
    act::Plan,
    actions::Step,
    engine::{Error, Result, require},
};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Node {
    pub plan: Plan,
    pub times: u8,
    /// Depend on the last checked output of an earlier node.
    pub when: Option<(usize, Value)>,
}

pub struct Batch(Vec<Node>);

/// Every dispatch returns structured evidence. A host that cannot verify
/// success must return an error or an unchecked receipt.
pub struct Receipt {
    pub output: Value,
    pub checked: bool,
}

pub trait Host {
    fn available(&self, program: &str) -> bool;
    fn authorize(&mut self, preview: &Value) -> bool;
    fn cancelled(&self) -> bool;
    /// # Errors
    /// Once dispatched, any failure can imply a partial external effect.
    fn dispatch(&mut self, plan: &Plan) -> Result<Receipt>;
}

fn effects(plan: &Plan) -> Vec<Value> {
    plan.action
        .steps
        .iter()
        .map(|step| match step {
            Step::Run(code) => json!({"shell":code}),
            Step::Set { name, line } => json!({"capture":name,"shell":line}),
            Step::Call {
                server, tool, args, ..
            } => json!({"mcp":server,"tool":tool,"template":args}),
        })
        .collect()
}

pub(crate) fn describe(plan: &Plan) -> Value {
    json!({"steps":effects(plan),"requires":plan.action.need,"check":plan.action.check,
        "rollback":plan.action.undo,"parameters":plan.vars})
}

impl Batch {
    /// # Errors
    /// Only backward references are legal. The entire expansion is bounded.
    pub fn compile(nodes: Vec<Node>) -> Result<Self> {
        require((1..=32).contains(&nodes.len()), "expected 1 to 32 nodes")?;
        let mut total = 0usize;
        for (index, node) in nodes.iter().enumerate() {
            require(
                node.when.as_ref().is_none_or(|(dep, _)| *dep < index),
                "cyclic or missing dependency",
            )?;
            let a = &node.plan.action;
            require(
                !a.steps.is_empty() && (1..=8).contains(&node.times),
                "invalid repetition",
            )?;
            let work = a
                .steps
                .len()
                .saturating_add(a.check.len())
                .saturating_add(a.undo.len());
            total = total.saturating_add(work.saturating_mul(usize::from(node.times)));
            require(
                total <= 128 && node.plan.vars.len() <= 32,
                "batch exceeds budget",
            )?;
            for (i, (key, value)) in node.plan.vars.iter().enumerate() {
                require(
                    crate::knowledge::key(key)
                        && value.len() <= 4096
                        && !value.contains('\0')
                        && !node.plan.vars.iter().take(i).any(|(name, _)| name == key),
                    "invalid argument",
                )?;
            }
            for step in &a.steps {
                if let Step::Call { args, .. } = step {
                    require(
                        serde_json::from_str::<Value>(args)?.is_object(),
                        "invalid tool arguments",
                    )?;
                }
            }
        }
        let batch = Self(nodes);
        require(
            batch.preview().to_string().len() <= 131_072,
            "plan too large",
        )?;
        Ok(batch)
    }

    #[must_use]
    pub fn preview(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|n| {
                    json!({"action":n.plan.action.name,
            "effects":describe(&n.plan),"repeat":n.times,"when":n.when})
                })
                .collect(),
        )
    }

    /// Consuming the batch prevents resuming a partially applied plan.
    /// # Errors
    /// A cancellation after dispatch, missing tool, denial or unchecked
    /// result stops the batch. The caller must inspect external state.
    pub fn execute(self, host: &mut dyn Host) -> Result<Vec<Option<Value>>> {
        let programs = self.0.iter().flat_map(|n| &n.plan.action.need);
        for name in programs {
            require(host.available(name), "missing dependency")?;
        }
        require(
            !host.cancelled() && host.authorize(&self.preview()),
            "batch not authorized",
        )?;
        let mut results: Vec<Option<Value>> = Vec::new();
        let mut started = false;
        for node in self.0 {
            if let Some((dep, want)) = &node.when
                && results.get(*dep).and_then(Option::as_ref) != Some(want)
            {
                results.push(None);
                continue;
            }
            let mut output = None;
            for _ in 0..node.times {
                if host.cancelled() {
                    return Err(Error::Invalid(if started {
                        "cancelled after dispatch, inspect state"
                    } else {
                        "cancelled"
                    }));
                }
                started = true;
                let receipt = host
                    .dispatch(&node.plan)
                    .map_err(|_| Error::Invalid("dispatch failed, inspect state before retry"))?;
                require(
                    receipt.checked && receipt.output.to_string().len() <= 8192,
                    "unchecked result, inspect state before retry",
                )?;
                output = Some(receipt.output);
            }
            results.push(output);
        }
        Ok(results)
    }
}

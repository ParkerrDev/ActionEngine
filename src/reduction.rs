//! Optimize a verified numeric trace over immutable, already authorized text.
//! This compiler cannot open files, call programs or remove permission checks.
//! Each evaluation receives fresh snapshots. No output survives the call.

use crate::engine::{Error, Result, require};
use crate::procedure::Count;
use std::thread;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_NODES: usize = 32;
const MISSING: Error = Error::Invalid("missing input or forward reference");

/// Indices refer to the supplied input slice or, for Add, earlier nodes.
/// Only a fixed literal from the procedure itself may be folded at compile time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op<'a> {
    Input(usize, Count),
    Literal(&'a str, Count),
    Add(usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Code {
    Count(usize, Count),
    Value(usize),
    Sum(usize, usize),
}

/// A candidate only. Hosts retain the original until measurements justify
/// promotion. The action, capabilities, checks and read order stay with them.
#[derive(Debug)]
pub struct Candidate {
    code: Vec<Code>,
    inputs: usize,
    result: usize,
}

fn get<T: Copy>(items: &[T], at: usize) -> Result<T> {
    items.get(at).copied().ok_or(MISSING)
}

fn sum(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b).ok_or(Error::Invalid("count overflow"))
}

// Validate even dead operations. Reject a plan whose worst-case arithmetic
// could fail, so removing an unused sum never conceals an overflow.
fn validate(nodes: &[Op<'_>], inputs: usize) -> Result<()> {
    require(
        (1..=MAX_NODES).contains(&nodes.len()) && inputs <= 8,
        "oversize reduction",
    )?;
    let mut limits = Vec::new();
    for node in nodes {
        let bound = match *node {
            Op::Input(i, _) => {
                require(i < inputs, "invalid input slot")?;
                MAX_BYTES
            }
            Op::Literal(text, _) => {
                require(text.len() <= 4096, "literal too large")?;
                text.len()
            }
            Op::Add(a, b) => sum(get(&limits, a)?, get(&limits, b)?)?,
        };
        limits.push(bound);
    }
    Ok(())
}

fn fold(node: Op<'_>, slots: &[Option<usize>], code: &[Code]) -> Result<Code> {
    match node {
        Op::Input(i, op) => Ok(Code::Count(i, op)),
        Op::Literal(text, op) => Ok(Code::Value(op.check(text))),
        Op::Add(a, b) => {
            let x = get(slots, a)?.ok_or(MISSING)?;
            let y = get(slots, b)?.ok_or(MISSING)?;
            match (get(code, x)?, get(code, y)?) {
                (Code::Value(left), Code::Value(right)) => Ok(Code::Value(sum(left, right)?)),
                _ => Ok(Code::Sum(x, y)),
            }
        }
    }
}

impl Candidate {
    /// Keep only the dependencies of the observed output. Duplicate reads of
    /// one snapshot share a count. Structural equality never aliases slots.
    /// # Errors
    /// Reject unbounded, cyclic or malformed traces before doing any work.
    pub fn compile(nodes: &[Op<'_>], inputs: usize, output: usize) -> Result<Self> {
        validate(nodes, inputs)?;
        let mut live = vec![false; nodes.len()];
        *live.get_mut(output).ok_or(MISSING)? = true;
        for (i, node) in nodes.iter().enumerate().rev() {
            if get(&live, i)?
                && let Op::Add(a, b) = *node
            {
                *live.get_mut(a).ok_or(MISSING)? = true;
                *live.get_mut(b).ok_or(MISSING)? = true;
            }
        }
        let mut code = Vec::new();
        let mut slots = Vec::new();
        for (node, keep) in nodes.iter().zip(live) {
            if !keep {
                slots.push(None);
                continue;
            }
            let op = fold(*node, &slots, &code)?;
            let index = code.iter().position(|c| *c == op).unwrap_or_else(|| {
                let at = code.len();
                code.push(op);
                at
            });
            slots.push(Some(index));
        }
        let result = get(&slots, output)?.ok_or(MISSING)?;
        Ok(Self {
            code,
            inputs,
            result,
        })
    }

    #[must_use]
    pub fn counts(&self) -> usize {
        self.code
            .iter()
            .filter(|c| matches!(c, Code::Count(..)))
            .count()
    }

    fn leaves(&self, input: &[&str]) -> Result<Vec<(Count, usize)>> {
        require(
            input.len() == self.inputs && input.iter().all(|s| s.len() <= MAX_BYTES),
            "wrong snapshot count or size",
        )?;
        Ok(self
            .code
            .iter()
            .filter_map(|node| match node {
                Code::Count(i, op) => Some((*op, *i)),
                _ => None,
            })
            .collect())
    }

    /// Evaluate in original dependency order. Parallelism is opt-in and
    /// confined to at most two workers counting immutable text.
    /// # Errors
    /// Returns a failure for invalid snapshots or a worker failure.
    pub fn evaluate(&self, input: &[&str], parallel: bool) -> Result<usize> {
        let leaves = self.leaves(input)?;
        let mut counts = evaluate_leaves(input, &leaves, parallel)?.into_iter();
        let mut values = Vec::with_capacity(self.code.len());
        for node in &self.code {
            let value = match *node {
                Code::Count(..) => counts.next().ok_or(MISSING)?,
                Code::Value(n) => n,
                Code::Sum(a, b) => sum(get(&values, a)?, get(&values, b)?)?,
            };
            values.push(value);
        }
        get(&values, self.result)
    }
}

fn evaluate_leaves(input: &[&str], work: &[(Count, usize)], parallel: bool) -> Result<Vec<usize>> {
    let count = |slice: &[(Count, usize)]| -> Result<Vec<usize>> {
        slice
            .iter()
            .map(|(op, i)| Ok(op.apply(get(input, *i)?)))
            .collect()
    };
    if !parallel || work.len() < 2 {
        return count(work);
    }
    let (first, second) = work.split_at(work.len() / 2);
    thread::scope(|scope| {
        let Ok(worker) = thread::Builder::new().spawn_scoped(scope, || count(second)) else {
            return count(work);
        };
        let left = count(first);
        let right = worker
            .join()
            .map_err(|_| Error::Invalid("worker failed"))??;
        let mut answer = left?;
        answer.extend(right);
        Ok(answer)
    })
}

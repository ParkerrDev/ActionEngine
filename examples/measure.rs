//! A host compares reductions on independent held-out snapshots. No file
//! system reads or actions are eligible for reordering in this example.
use actionshellengine::procedure::Count::{Bytes, Lines, Words};
use actionshellengine::reduction::{
    Candidate,
    Op::{Add, Input, Literal},
};
use anyhow::{Result, ensure};
use std::hint::black_box;
use std::io::Write as _;
use std::time::Instant;

fn trial(plan: &Candidate, a: &str, b: &str, reverse: bool) -> Result<(u128, u128)> {
    let gold = Words
        .check(a)
        .checked_mul(2)
        .and_then(|n| n.checked_add(Words.check(b)))
        .and_then(|n| n.checked_add(2));
    let measure = |parallel| -> Result<u128> {
        let start = Instant::now();
        let output = plan.evaluate(black_box(&[a, b]), parallel)?;
        let elapsed = start.elapsed().as_nanos();
        ensure!(Some(output) == gold, "counterexample");
        Ok(elapsed)
    };
    if reverse {
        let worker = measure(true)?;
        Ok((measure(false)?, worker))
    } else {
        Ok((measure(false)?, measure(true)?))
    }
}

fn main() -> Result<()> {
    let trace = [
        Input(0, Words),
        Input(1, Lines),
        Input(1, Words),
        Input(0, Words),
        Add(0, 3),
        Add(2, 4),
        Literal("é", Bytes),
        Add(5, 6),
    ];
    let plan = Candidate::compile(&trace, 2, 7)?;
    let mut serial = Vec::new();
    let mut parallel = Vec::new();
    let mut wins = 0usize;
    for seed in 0..9usize {
        let a = format!("one {seed} two\n").repeat(32768);
        let b = format!("β\t{seed}\u{2003}three\r\n").repeat(32768);
        let (base, proposed) = trial(&plan, &a, &b, seed.is_multiple_of(2))?;
        serial.push(base);
        parallel.push(proposed);
        wins = wins.saturating_add(usize::from(proposed < base));
    }
    serial.sort_unstable();
    parallel.sort_unstable();
    let base = *serial
        .get(4)
        .ok_or_else(|| anyhow::anyhow!("no baseline"))?;
    let proposed = *parallel
        .get(4)
        .ok_or_else(|| anyhow::anyhow!("no candidate"))?;
    let eligible = wins >= 7 && proposed.saturating_mul(10) < base.saturating_mul(9);
    writeln!(
        std::io::stdout().lock(),
        "{}",
        serde_json::json!({"counts":plan.counts(),"paired_trials":9,
        "serial_ns":base,"parallel_ns":proposed,"parallel_wins":wins,"eligible":eligible})
    )?;
    Ok(())
}

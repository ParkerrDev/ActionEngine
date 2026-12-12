use pbrain::engine::Engine;
use serde_json::{Value, json};
use std::fs;
type Test = Result<(), Box<dyn std::error::Error>>;
fn op(e: &mut Engine, mut v: Value) -> pbrain::engine::Result<Value> {
    pbrain::util::put(&mut v, "version", json!(1));
    pbrain::util::put(&mut v, "consent", json!(true));
    e.request(&v)
}

#[test]
fn only_varying_verified_slots_transfer_and_corrections_revoke() -> Test {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut e = Engine::open(&dir.join("db"), dir)?;
    for name in ["a", "b", "c", "d"] {
        fs::write(dir.join(name), "a b\nc")?;
    }
    let example = |a: &str, b: &str| {
        json!({"op":"observe","text":format!("total words in {a} and {b}"),"source":"fixture",
        "steps":[{"op":"words","path":a},{"op":"words","path":b}],"answer":"6"})
    };
    let run = json!({"op":"run","text":"how many words across d and a?"});
    op(&mut e, example("a", "b"))?;
    op(&mut e, example("c", "b"))?;
    assert!(op(&mut e, run.clone()).is_err());
    let active = op(&mut e, example("c", "d"))?;
    assert_eq!(op(&mut e, run.clone())?.get("text"), Some(&json!("6")));
    let correction = op(
        &mut e,
        json!({"op":"correct","revision":active.get("revision")}),
    )?;
    assert!(op(&mut e, run.clone()).is_err());
    assert!(op(&mut e, example("a", "b")).is_err());
    op(
        &mut e,
        json!({"op":"undo","revision":correction.get("revision")}),
    )?;
    fs::remove_file(dir.join("d"))?;
    assert!(op(&mut e, run.clone()).is_err());
    fs::write(dir.join("d"), "today")?;
    assert_eq!(op(&mut e, run)?.get("text"), Some(&json!("4")));
    op(&mut e, json!({"op":"feedback","outcome":"cancelled"}))?;
    let stats = op(&mut e, json!({"op":"stats"}))?;
    assert_eq!(stats.pointer("/outcomes/cancelled"), Some(&json!(1)));
    assert_eq!(stats.pointer("/outcomes/unavailable"), Some(&json!(1)));
    Ok(())
}

#[test]
fn literal_filter_never_interprets_expressions() -> Test {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut e = Engine::open(&dir.join("db"), dir)?;
    for (file, word) in [("a", "red"), ("b", "green")] {
        fs::write(dir.join(file), format!("{word}\nblue\nblue"))?;
        op(
            &mut e,
            json!({"op":"observe","source":"fixture","text":format!("count lines containing {word} in {file}"),
            "steps":[{"op":"lines","path":file}],"filter":word,"answer":"1"}),
        )?;
    }
    let run =
        |term: &str| json!({"op":"run","text":format!("how many lines contain {term} in b?")});
    assert_eq!(op(&mut e, run("blue"))?.get("text"), Some(&json!("2")));
    assert_eq!(op(&mut e, run("absent"))?.get("text"), Some(&json!("0")));
    assert!(op(&mut e, run(".*")).is_err());
    Ok(())
}

#[test]
fn sequence_mining_is_non_overlapping_and_advisory() -> Test {
    let dir = tempfile::tempdir()?;
    let mut e = Engine::open(&dir.path().join("db"), dir.path())?;
    for name in ["a", "b"] {
        fs::write(dir.path().join(name), "word")?;
        for kind in ["bytes", "lines"] {
            let answer = if kind == "bytes" { "4" } else { "1" };
            op(
                &mut e,
                json!({"op":"observe","source":"fixture","text":format!("count {kind} in {name}"),
                "answer":answer,"steps":[{"op":kind,"path":name}]}),
            )?;
        }
    }
    for kind in ["bytes", "lines", "bytes", "lines"] {
        op(
            &mut e,
            json!({"op":"run","text":format!("count {kind} in a")}),
        )?;
    }
    let mined = op(&mut e, json!({"op":"mine"}))?;
    assert_eq!(mined.pointer("/sequences/0/support"), Some(&json!(2)));
    assert_eq!(
        mined.pointer("/sequences/0/requires_review"),
        Some(&json!(true))
    );
    let plan = op(&mut e, json!({"op":"suggest","text":"count bytes in b"}))?;
    assert_eq!(plan.get("strategy"), Some(&json!("action")));
    let plan = op(&mut e, json!({"op":"suggest","text":"which one?"}))?;
    assert_eq!(plan.get("strategy"), Some(&json!("ask")));
    Ok(())
}

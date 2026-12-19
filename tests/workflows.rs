use actionshellengine::engine::Engine;
use serde_json::{Value, json};
use std::fs;
type Test = Result<(), Box<dyn std::error::Error>>;
fn op(e: &mut Engine, mut v: Value) -> actionshellengine::engine::Result<Value> {
    actionshellengine::util::put(&mut v, "version", json!(1));
    actionshellengine::util::put(&mut v, "consent", json!(true));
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

#[test]
fn optional_counters_are_typed_and_cannot_create_a_verified_result() -> Test {
    let tmp = tempfile::tempdir()?;
    let mut e = Engine::open(&tmp.path().join("db"), tmp.path())?;
    op(
        &mut e,
        json!({"op":"feedback","outcome":"failure","usage":{"input_tokens":40,"output_tokens":3,"latency_ms":75}}),
    )?;
    assert!(
        op(
            &mut e,
            json!({"op":"feedback","outcome":"unknown","usage":{"text":"unused"}})
        )
        .is_err()
    );
    assert!(op(&mut e, json!({"op":"feedback","outcome":"ok"})).is_err());
    let stats = op(&mut e, json!({"op":"stats"}))?;
    assert_eq!(stats.get("successful"), Some(&json!(0)));
    assert_eq!(stats.pointer("/host_usage/input_tokens"), Some(&json!(40)));
    assert_eq!(stats.pointer("/host_usage/cost_micros"), Some(&Value::Null));
    Ok(())
}

#[test]
fn stale_implementation_is_quarantined_and_can_be_reverted() -> Test {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let db = root.join("db");
    let mut e = Engine::open(&db, root)?;
    for path in ["a", "b"] {
        fs::write(root.join(path), "row")?;
        op(
            &mut e,
            json!({"op":"observe","source":"fixture","steps":[{"op":"lines","path":path}],
            "text":format!("count lines in {path}"),"answer":"1"}),
        )?;
    }
    let raw = rusqlite::Connection::open(&db)?;
    raw.execute_batch(
        "INSERT INTO revisions(scope,name,status,previous,body,source)
        SELECT scope,name,'optimized',id,json_set(body,'$.implementation','obsolete'),'fixture'
        FROM revisions WHERE id=2; UPDATE heads SET rev=3;",
    )?;
    let run = json!({"op":"run","text":"count lines in a"});
    assert!(op(&mut e, run.clone()).is_err());
    let verification = op(&mut e, json!({"op":"verify","revision":3}))?;
    assert_eq!(verification.get("status"), Some(&json!("quarantined")));
    op(&mut e, json!({"op":"undo","revision":4}))?;
    op(&mut e, json!({"op":"undo","revision":3}))?;
    assert_eq!(op(&mut e, run)?.get("text"), Some(&json!("1")));
    Ok(())
}

#[test]
fn maintenance_preserves_pins_and_can_be_undone() -> Test {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let db = root.join("db");
    let mut e = Engine::open(&db, root)?;
    for (name, pin) in [("temporary", false), ("protected", true)] {
        op(
            &mut e,
            json!({"op":"learn","kind":"fact","name":name,"content":name,"pinned":pin}),
        )?;
    }
    rusqlite::Connection::open(&db)?.execute("UPDATE revisions SET created=1", [])?;
    let report = op(&mut e, json!({"op":"archive","days":60}))?;
    assert_eq!(
        report.pointer("/archived/0/name"),
        Some(&json!("fact/temporary"))
    );
    assert!(report.pointer("/archived/1").is_none());
    op(&mut e, json!({"op":"undo","revision":3}))?;
    assert_eq!(
        op(&mut e, json!({"op":"memory"}))?
            .get("memory")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    Ok(())
}

#[test]
fn host_cost_order_cannot_grant_a_model_or_automate_a_reviewed_skill() -> Test {
    let dir = tempfile::tempdir()?;
    let mut e = Engine::open(&dir.path().join("db"), dir.path())?;
    let ask = |available: bool| {
        json!({"op":"suggest","text":"review","small_model":true,
        "agent":available,"model_order":["agent","small_model"]})
    };
    assert_eq!(
        op(&mut e, ask(true))?.get("strategy"),
        Some(&json!("agent"))
    );
    assert_eq!(
        op(&mut e, ask(false))?.get("strategy"),
        Some(&json!("small_model"))
    );
    assert!(
        op(
            &mut e,
            json!({"op":"suggest","text":"review","model_order":["invalid"]})
        )
        .is_err()
    );
    let mut action = None;
    for path in ["a", "b"] {
        fs::write(dir.path().join(path), "hello")?;
        let observation = op(
            &mut e,
            json!({"op":"observe","source":"test",
            "text":format!("count words in {path}"),"steps":[{"op":"words","path":path}],"answer":"1"}),
        )?;
        action = observation.get("revision").cloned();
    }
    op(
        &mut e,
        json!({"op":"learn","kind":"skill","name":"review","content":"Count words, then review the change.","dependency":action}),
    )?;
    let plan = op(&mut e, ask(true))?;
    assert_eq!(plan.get("strategy"), Some(&json!("partial_plan")));
    assert_eq!(plan.get("revision"), action.as_ref());
    assert_eq!(plan.get("requires_review"), Some(&json!(true)));
    assert_eq!(plan.get("inference"), Some(&json!(0)));
    assert_eq!(
        op(&mut e, json!({"op":"stats"}))?.get("runs"),
        Some(&json!(0))
    );
    let correction = op(&mut e, json!({"op":"correct","revision":action}))?;
    assert_ne!(
        op(&mut e, ask(true))?.get("strategy"),
        Some(&json!("partial_plan"))
    );
    op(
        &mut e,
        json!({"op":"undo","revision":correction.get("revision")}),
    )?;
    assert_eq!(
        op(&mut e, ask(true))?.get("strategy"),
        Some(&json!("partial_plan"))
    );
    Ok(())
}

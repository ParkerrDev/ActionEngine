use actionshellengine::engine::Engine;
use serde_json::json;
use std::io::Write as _;
use std::process::{Command, Stdio};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn independent_processes_update_distinct_heads() -> Test {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut workers = Vec::new();
    for i in 0..8 {
        let mut child = Command::new(env!("CARGO_BIN_EXE_actionshellengine"))
            .env("ACTIONSHELLENGINE_HOME", root)
            .current_dir(root)
            .args(["learn", "fact", &format!("fact{i}"), "--consent"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        writeln!(
            child.stdin.take().ok_or("stdin")?,
            "release fingerprint {i}"
        )?;
        workers.push(child);
    }
    for mut child in workers {
        assert!(child.wait()?.success());
    }
    let mut e = Engine::open(&root.join("state.db"), root)?;
    let data = e.request(&json!({"version":1,"op":"memory","text":"fingerprint"}))?;
    assert_eq!(
        data.get("memory")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(8)
    );
    Ok(())
}

#[test]
fn interrupted_writer_never_moves_the_head() -> Test {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let file = root.join("state.db");
    let mut e = Engine::open(&file, root)?;
    e.request(&json!({"version":1,"op":"learn","kind":"fact","name":"test","content":"first","consent":true}))?;
    drop(e);
    let mut child=Command::new("python3").arg("-c").arg(
        "import sqlite3,os,sys; c=sqlite3.connect(sys.argv[1]); c.execute('BEGIN IMMEDIATE'); c.execute('DELETE FROM heads'); os._exit(17)"
    ).arg(&file).spawn()?;
    assert_eq!(child.wait()?.code(), Some(17));
    let mut e = Engine::open(&file, root)?;
    assert_eq!(
        e.request(&json!({"version":1,"op":"memory"}))?
            .pointer("/memory/0/content"),
        Some(&json!("first"))
    );
    Ok(())
}

#[test]
fn learning_and_recording_opt_out() -> Test {
    let tmp = tempfile::tempdir()?;
    for flag in [
        "ACTIONSHELLENGINE_RECORD",
        "BS_RECORD",
        "ACTIONSHELLENGINE_LEARN",
        "BS_LEARN",
    ] {
        for setting in ["off", "0", "FaLsE", "no"] {
            let mut child = Command::new(env!("CARGO_BIN_EXE_actionshellengine"))
                .current_dir(tmp.path())
                .env("ACTIONSHELLENGINE_HOME", tmp.path())
                .env(flag, setting)
                .args(["learn", "fact", "test", "--consent"])
                .stdin(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            writeln!(child.stdin.take().ok_or("stdin")?, "private")?;
            assert!(!child.wait()?.success());
        }
    }
    let mut e = Engine::open(&tmp.path().join("state.db"), tmp.path())?;
    assert_eq!(
        e.request(&json!({"version":1,"op":"history"}))?,
        json!({"history":[]})
    );
    Ok(())
}

#[test]
fn a_long_lived_engine_rejects_a_replaced_project() -> Test {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("work");
    let previous = tmp.path().join("previous");
    std::fs::create_dir(&root)?;
    let mut e = Engine::open(&tmp.path().join("db"), &root)?;
    for name in ["a", "b"] {
        std::fs::write(root.join(name), "original")?;
        e.request(
            &json!({"version":1,"op":"observe","text":format!("count lines in {name}"),
            "steps":[{"op":"lines","path":name}],"source":"test","answer":"1","consent":true}),
        )?;
    }
    let run = json!({"version":1,"op":"run","text":"count lines in a","consent":true});
    std::fs::rename(&root, &previous)?;
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("a"), "different\nproject")?;
    assert!(e.request(&run).is_err());
    assert!(e.request(&json!({"version":1,"op":"actions"})).is_err());
    std::fs::rename(&root, tmp.path().join("other"))?;
    std::fs::rename(previous, root)?;
    assert_eq!(e.request(&run)?.get("text"), Some(&json!("1")));
    Ok(())
}

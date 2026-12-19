use actionshellengine::engine::Engine;
use serde_json::{Value, json};
use std::{fs, path::Path};
type Test = Result<(), Box<dyn std::error::Error>>;

fn example(file: &str, answer: &str) -> Value {
    json!({"op":"observe","version":1,"source":"example","text":format!("count lines in {file}"),
        "steps":[{"op":"lines","path":file}],"answer":answer,"consent":true})
}
fn run(file: &str) -> Value {
    json!({"version":1,"op":"run","consent":true,"text":format!("how many lines in {file}?")})
}
fn setup(dir: &Path) -> Result<Engine, Box<dyn std::error::Error>> {
    fs::write(dir.join("a"), "a\nb\n")?;
    fs::write(dir.join("b"), "b")?;
    fs::write(dir.join("c"), "1\n2\n3")?;
    Ok(Engine::open(&dir.join("test.db"), dir)?)
}

#[test]
fn distinct_verified_evidence_generalizes_and_undo_revokes_it() -> Test {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut e = setup(dir)?;
    assert!(e.request(&example("a", "3")).is_err());
    let first = e.request(&example("a", "2"))?;
    assert_eq!(e.request(&example("a", "2"))?, first);
    assert!(e.request(&run("c")).is_err());
    let second = e.request(&example("b", "1"))?;
    drop(e);
    let mut e = Engine::open(&dir.join("test.db"), dir)?;
    let result = e.request(&run("c"))?;
    assert_eq!(result.get("text"), Some(&json!("3")));
    assert_eq!(result.get("tokens"), Some(&json!(0)));
    let other = tempfile::tempdir()?;
    fs::write(other.path().join("c"), "x")?;
    let mut unrelated = Engine::open(&dir.join("test.db"), other.path())?;
    assert!(unrelated.request(&run("c")).is_err());
    let undo =
        |v: &Value| json!({"op":"undo","consent":true,"version":1,"revision":v.get("revision")});
    assert!(e.request(&undo(&first)).is_err());
    e.request(&undo(&second))?;
    assert!(e.request(&run("c")).is_err());
    Ok(())
}

#[test]
fn no_ungranted_or_ambiguous_or_escaping_reads() -> Test {
    let tmp = tempfile::tempdir()?;
    let mut e = setup(tmp.path())?;
    let mut v = example("a", "2");
    actionshellengine::util::put(&mut v, "consent", json!(false));
    assert!(e.request(&v).is_err());
    e.request(&example("a", "2"))?;
    e.request(&example("b", "1"))?;
    std::os::unix::fs::symlink("a", tmp.path().join("alias"))?;
    for file in [
        "alias",
        "../x",
        "/etc/hosts",
        "a and b",
        ".env",
        "a;echo",
        "missing",
    ] {
        assert!(e.request(&run(file)).is_err());
    }
    let mut v = run("a");
    actionshellengine::util::put(&mut v, "consent", json!(false));
    assert!(e.request(&v).is_err());
    Ok(())
}

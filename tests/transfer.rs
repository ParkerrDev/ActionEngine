use actionshellengine::engine::Engine;
use serde_json::{Value, json};
use std::fs;
type Test = Result<(), Box<dyn std::error::Error>>;
fn req(e: &mut Engine, mut body: Value) -> actionshellengine::engine::Result<Value> {
    actionshellengine::util::put(&mut body, "version", json!(1));
    actionshellengine::util::put(&mut body, "consent", json!(true));
    e.request(&body)
}

#[test]
fn imports_require_local_evidence_and_keep_conflicts() -> Test {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut a = Engine::open(&dir.join("sender"), dir)?;
    let mut b = Engine::open(&dir.join("receiver"), dir)?;
    let observe = |file: &str| json!({"op":"observe","source":"fixture","steps":[{"op":"lines","path":file}],"text":format!("count lines in {file}"),"answer":"1"});
    for file in ["a", "b"] {
        fs::write(dir.join(file), "text")?;
        req(&mut a, observe(file))?;
    }
    let exported = req(
        &mut a,
        json!({"op":"export","name":"count-lines","revision":2,"channel":"openair"}),
    )?;
    let import = json!({"op":"import","channel":"openair","bundle":exported.get("bundle")});
    let mut bad = import.clone();
    actionshellengine::util::put(&mut bad, "channel", json!("unrelated"));
    assert!(req(&mut b, bad).is_err());
    let mut bad = import.clone();
    actionshellengine::util::put(
        bad.get_mut("bundle").ok_or("no bundle")?,
        "content",
        json!("words"),
    );
    assert!(req(&mut b, bad).is_err());
    let stage = req(&mut b, import.clone())?;
    assert_eq!(stage.get("status"), Some(&json!("staged")));
    assert_eq!(req(&mut b, import)?.get("duplicate"), Some(&json!(true)));
    assert!(req(&mut b, json!({"op":"verify","revision":1})).is_err());
    let run = json!({"op":"run","text":"count lines in a"});
    assert!(req(&mut b, run.clone()).is_err());
    req(&mut b, observe("a"))?;
    assert!(req(&mut b, run.clone()).is_err());
    req(&mut b, observe("b"))?;
    assert_eq!(req(&mut b, run)?.get("tokens"), Some(&json!(0)));
    Ok(())
}

#[test]
fn markdown_review_retrieval_and_retirement() -> Test {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut a = Engine::open(&dir.join("sender"), dir)?;
    let mut b = Engine::open(&dir.join("receiver"), dir)?;
    let learn = |s: &str| json!({"op":"learn","kind":"skill","name":"release","content":s});
    assert!(req(&mut a, learn("password=guess")).is_err());
    let note = learn("Verify the artifact checksum.");
    req(&mut a, note.clone())?;
    req(&mut a, note)?;
    let query = |q: &str| json!({"op":"skills","text":q});
    for term in ["artifact", "check", "release", "relaese", ""] {
        assert_eq!(
            req(&mut a, query(term))?.pointer("/skills/0/revision"),
            Some(&json!(1))
        );
    }
    let export =
        |id: i64| json!({"op":"export","name":"skill/release","revision":id,"channel":"lab"});
    let import = |v: Value| json!({"op":"import","channel":"lab","bundle":v.get("bundle")});
    req(&mut b, import(req(&mut a, export(1))?))?;
    assert_eq!(req(&mut b, query(""))?, json!({"skills":[]}));
    req(&mut b, json!({"op":"verify","revision":1}))?;
    assert!(
        req(&mut b, query("artifact"))?
            .pointer("/skills/0")
            .is_some()
    );
    let mut edit = learn("Sign the package.");
    assert!(req(&mut a, edit.clone()).is_err());
    actionshellengine::util::put(&mut edit, "revision", json!(1));
    req(&mut a, edit)?;
    assert!(req(&mut b, import(req(&mut a, export(2))?)).is_err());
    req(&mut b, json!({"op":"forget","revision":2}))?;
    assert_eq!(req(&mut b, query(""))?, json!({"skills":[]}));
    req(&mut b, json!({"op":"undo","revision":3}))?;
    assert!(
        req(&mut b, query("artifact"))?
            .pointer("/skills/0")
            .is_some()
    );
    Ok(())
}

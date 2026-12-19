use serde_json::{Value, json};
use std::{
    io::Write as _,
    process::{Command, Stdio},
};

#[test]
fn read_only_mcp_discovery_and_malformed_recovery() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_actionshellengine"))
        .arg("mcp")
        .current_dir(dir.path())
        .env("ACTIONSHELLENGINE_HOME", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    writeln!(stdin, "bad frame")?;
    for (id, method, name) in [
        (1, "initialize", ""),
        (2, "tools/list", ""),
        (3, "tools/call", "import"),
        (4, "tools/call", "stats"),
    ] {
        let msg =
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"name":name,"arguments":{}}});
        writeln!(stdin, "{msg}")?;
    }
    drop(stdin);
    let reply = child.wait_with_output()?;
    assert!(reply.status.success());
    let text = String::from_utf8(reply.stdout)?;
    let rows = text
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    let [invalid, init, list, denied, ok] = rows.as_slice() else {
        return Err("missing replies".into());
    };
    assert_eq!(invalid.pointer("/error/code"), Some(&json!(-32700)));
    assert!(init.pointer("/result/capabilities/tools").is_some());
    assert!(list.to_string().contains("skills"));
    assert_eq!(denied.pointer("/error/code"), Some(&json!(-32602)));
    assert_eq!(ok.pointer("/result/isError"), Some(&json!(false)));
    Ok(())
}

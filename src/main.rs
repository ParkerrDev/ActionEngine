//! Versioned client for local records. MCP exposes read-only discovery by default.
use actionshellengine::engine::{Engine, database};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::io::{BufRead as _, Read as _, Write as _};

const OPS: &[&str] = &[
    "observe", "run", "explain", "history", "actions", "stats", "undo", "learn", "memory",
    "skills", "export", "import", "verify", "inspect", "forget", "correct", "feedback", "optimize",
    "suggest", "mine", "archive",
];
const HELP: &str = "ActionShellEngine  ·  project knowledge and verified actions

  actionshellengine protocol
  actionshellengine rpc
  actionshellengine mcp
  actionshellengine observe lines|words|bytes FILE ANSWER --consent
  actionshellengine explain REQUEST
  actionshellengine suggest REQUEST
  actionshellengine mine
  actionshellengine archive DAYS --consent
  actionshellengine run REQUEST --consent
  actionshellengine actions | history | stats
  actionshellengine memory|skills [QUERY]
  actionshellengine learn KIND NAME [PREVIOUS_REVISION] --consent < note.md
  actionshellengine inspect REVISION
  actionshellengine export NAME REVISION CHANNEL --consent
  actionshellengine import CHANNEL --consent < bundle.json
  actionshellengine verify|optimize|correct|forget|undo REVISION --consent";

fn send(v: &Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}")?;
    out.flush()?;
    Ok(())
}

fn rpc(engine: &mut Engine, req: &Value) -> Value {
    let id = req.get("id");
    match engine.request(req) {
        Ok(data) => json!({"version":1,"id":id,"type":"result","data":data}),
        Err(e) => json!({"version":1,"id":id,"type":"error","message":e.to_string()}),
    }
}

fn mcp(engine: &mut Engine, req: &Value) -> Option<Value> {
    let id = req.get("id")?;
    let error = |code: i32, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    let tools = ["actions", "explain", "stats", "memory", "skills", "suggest"];
    let method = req.get("method").and_then(Value::as_str);
    let result = match method {
        Some("initialize") => json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},
            "serverInfo":{"name":"actionshellengine","version":env!("CARGO_PKG_VERSION")}}),
        Some("ping") => json!({}),
        Some("tools/list") => {
            json!({"tools":tools.map(|op|json!({"name":op,"description":format!("Project {op}. Read only."),
            "inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"additionalProperties":false}}))})
        }
        Some("tools/call") => {
            let name = req
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !tools.contains(&name) {
                return Some(error(-32602, "unknown tool"));
            }
            let frame = json!({"version":1,"op":name,"text":req.pointer("/params/arguments/text")});
            let result = engine.request(&frame);
            json!({"isError":result.is_err(),"content":[{"type":"text","text":result.map_or_else(|e|e.to_string(),|v|v.to_string())}]})
        }
        _ => return Some(error(-32601, "unknown method")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn stream(engine: &mut Engine, is_mcp: bool) -> Result<()> {
    let mut input = std::io::stdin().lock();
    for _ in 0..100_000 {
        let mut line = String::new();
        let n = input.by_ref().take(1_048_577).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        ensure!(n <= 1_048_576, "oversized frame");
        let parsed = serde_json::from_str::<Value>(&line);
        let v = match parsed {
            Ok(req) if is_mcp => mcp(engine, &req),
            Ok(req) => Some(rpc(engine, &req)),
            Err(_) if is_mcp => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"invalid JSON"}}),
            ),
            Err(_) => Some(json!({"version":1,"type":"error","id":null,"message":"invalid JSON"})),
        };
        if let Some(value) = v {
            send(&value)?;
        }
    }
    Ok(())
}

fn input() -> Result<String> {
    let mut text = String::new();
    std::io::stdin().take(65537).read_to_string(&mut text)?;
    ensure!(text.len() <= 65536, "input too long");
    Ok(text)
}

fn command(engine: &mut Engine, op: &str, mut args: Vec<String>) -> Result<()> {
    let consent = args.last().is_some_and(|s| s == "--consent");
    if consent {
        args.pop();
    }
    let mut v = json!({"version":1,"op":op,"consent":consent,"text":args.join(" ")});
    match (op, args.as_slice()) {
        ("archive", [days]) => {
            actionshellengine::util::put(&mut v, "days", json!(days.parse::<u16>()?));
        }
        ("observe", [kind, path, answer]) => {
            v = json!({"version":1,"op":op,"consent":consent,"source":"cli","text":format!("count {kind} in {path}"),
                "steps":[{"op":kind,"path":path}],"answer":answer});
        }
        ("learn", [kind, name, rest @ ..]) if rest.len() <= 1 => {
            v = json!({"version":1,"op":op,"consent":consent,"kind":kind,"name":name,"content":input()?});
            if let Some(id) = rest.first() {
                actionshellengine::util::put(&mut v, "revision", json!(id.parse::<i64>()?));
            }
        }
        ("export", [name, id, channel]) => {
            v = json!({"version":1,"op":op,"consent":consent,"name":name,"revision":id.parse::<i64>()?,"channel":channel});
        }
        ("import", [channel]) => {
            let obj: Value = serde_json::from_str(&input()?)?;
            v = json!({"version":1,"op":op,"consent":consent,"channel":channel,"bundle":obj.get("bundle").unwrap_or(&obj)});
        }
        ("undo" | "optimize" | "verify" | "inspect" | "forget" | "correct", [id]) => {
            actionshellengine::util::put(&mut v, "revision", json!(id.parse::<i64>()?));
        }
        _ => {}
    }
    let data = engine.request(&v)?;
    send(&data)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let op = args.next().unwrap_or_default();
    match op.as_str() {
        "--help" | "help" | "" => return Ok(writeln!(std::io::stdout(), "{HELP}")?),
        "--version" => {
            return Ok(writeln!(
                std::io::stdout(),
                "actionshellengine {}",
                env!("CARGO_PKG_VERSION")
            )?);
        }
        "protocol" => return send(&json!({"version":1,"capabilities":OPS})),
        _ => {}
    }
    let root = std::env::current_dir().context("project")?;
    let mut engine = Engine::open(&database(), &root)?;
    match op.as_str() {
        "rpc" | "mcp" => stream(&mut engine, op == "mcp"),
        _ => command(&mut engine, &op, args.collect()),
    }
}

//! The trace: what each layer did with a line, how long it took, and what
//! the model was shown. Every layer adds one record as it finishes; the
//! view (`bs watch`) and the text form (`bs trace`) are drawn from the
//! same file, so a person and an agent read the same thing.
//!
//! A record is one JSON line: the line's id, when the work started, the
//! layer, a name, how long it took, and a few fields of its own. The
//! prompt's own hook writes the commands bash ran as a plainer line (see
//! [`shell_line`]), with no process started to do it.

use serde_json::{Map, Value, json};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The trace is cut back to its newer half when it passes this size.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// The most of one text (a prompt, an answer) a record keeps.
pub const MAX_TEXT: usize = 24 * 1024;
/// The most records read back for a view.
const MAX_READ: usize = 20_000;

/// One thing a layer did.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// The line it belongs to.
    pub id: String,
    /// When it started, in milliseconds since 1970.
    pub at: u64,
    /// The layer: gate, math, match, pick, model, tool, step, mcp, set,
    /// check, shell.
    pub kind: String,
    /// What, in a few words: the lane, the action, the tool, the command.
    pub name: String,
    /// How long it took, in nanoseconds.
    pub ns: u64,
    /// The layer's own fields: `line`, `why`, `saw`, `said`, `in`, `out`,
    /// `code`, and so on.
    pub more: Map<String, Value>,
}

impl Span {
    /// A field as text, or "".
    #[must_use]
    pub fn text(&self, key: &str) -> &str {
        self.more.get(key).and_then(Value::as_str).unwrap_or("")
    }

    /// A field as a number.
    #[must_use]
    pub fn number(&self, key: &str) -> Option<u64> {
        self.more.get(key).and_then(Value::as_u64)
    }

    /// When it ended, in milliseconds since 1970.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.at.saturating_add(self.ns / 1_000_000)
    }
}

/// Where the trace is kept.
#[must_use]
pub fn file() -> PathBuf {
    crate::util::xdg("XDG_STATE_HOME", ".local/state")
        .join("actionshell")
        .join("trace.jsonl")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The id of the line this process works on: the prompt's (`BS_TRACE`),
/// or one made here. `None` when tracing is off (`BS_TRACE=off`).
fn id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    // A test's work is not the user's: it stays out of their trace.
    if cfg!(test) || crate::util::disabled("RECORD") {
        return None;
    }
    ID.get_or_init(|| match crate::util::var("TRACE") {
        Ok(v) if v == "off" => None,
        Ok(v) if !v.is_empty() => Some(v),
        _ => Some(format!("{}.{}", now_ms(), std::process::id())),
    })
    .as_deref()
}

/// Whether the id came from the prompt, which has then already noted the
/// gate's part.
#[must_use]
pub fn inherited() -> bool {
    crate::util::var("TRACE").is_ok_and(|v| !v.is_empty() && v != "off")
}

/// Adds a record for work that started at `started` and ends now. Failing
/// to write is no error: the work itself never waits on its trace.
pub fn note(kind: &str, name: &str, started: Instant, more: Value) {
    took(kind, name, started.elapsed(), more);
}

/// Adds a record for work that took `spent` and ends now.
pub fn took(kind: &str, name: &str, spent: Duration, more: Value) {
    let Some(id) = id() else {
        return;
    };
    let ns = u64::try_from(spent.as_nanos()).unwrap_or(u64::MAX);
    let mut record = match more {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    for value in record.values_mut() {
        if let Value::String(text) = value
            && text.len() > MAX_TEXT
        {
            let cut = crate::util::head(text, MAX_TEXT).to_owned();
            *text = format!(
                "{cut}\n[cut: {} more bytes]",
                text.len().saturating_sub(cut.len())
            );
        }
    }
    record.insert("id".to_owned(), json!(id));
    record.insert(
        "at".to_owned(),
        json!(now_ms().saturating_sub(ns / 1_000_000)),
    );
    record.insert("kind".to_owned(), json!(kind));
    record.insert("name".to_owned(), json!(name));
    record.insert("ns".to_owned(), json!(ns));
    let mut line = Value::Object(record).to_string();
    line.push('\n');
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        // One write for the whole line, so lines of two processes never mix.
        let _ = f.write_all(line.as_bytes());
    }
}

/// Cuts the trace back to its newer half once it is too long. Called where
/// a moment more does not matter (a request, never the gate).
pub fn trim() {
    let path = file();
    let long = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
    if !long {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let half = text.len() / 2;
    let from = text
        .get(half..)
        .and_then(|rest| rest.find('\n'))
        .map_or(text.len(), |i| half.saturating_add(i).saturating_add(1));
    let _ = std::fs::write(&path, text.get(from..).unwrap_or(""));
}

/// The commands bash ran last, oldest first: each with how it ended. Only
/// those of the last `within` seconds, and at most `most` of them. The
/// model is told these with a request, so that "why did that fail" has a
/// "that".
#[must_use]
pub fn recent(most: usize, within: u64) -> Vec<(String, i64)> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    if cfg!(test) {
        return Vec::new();
    }
    let mut text = String::new();
    let read = std::fs::File::open(file()).and_then(|mut f| {
        let size = f.metadata()?.len();
        f.seek(SeekFrom::Start(size.saturating_sub(64 * 1024)))?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        text = String::from_utf8_lossy(&bytes).into_owned();
        Ok(())
    });
    if read.is_err() {
        return Vec::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let mut out: Vec<(String, i64)> = text
        .lines()
        .rev()
        .filter_map(shell_line)
        .filter(|s| now.saturating_sub(s.at) <= within.saturating_mul(1000))
        .take(most)
        .map(|s| {
            let code = s.more.get("code").and_then(Value::as_i64).unwrap_or(0);
            (s.name, code)
        })
        .collect();
    out.reverse();
    out
}

/// A command bash ran itself, as the prompt's hook writes it:
/// `S <tab> id <tab> started <tab> ended <tab> status <tab> command`, the
/// times in seconds with a fraction (bash's `EPOCHREALTIME`).
fn shell_line(line: &str) -> Option<Span> {
    let mut parts = line.splitn(6, '\t');
    if parts.next() != Some("S") {
        return None;
    }
    let id = parts.next()?.to_owned();
    let micros = |text: &str| {
        let (secs, frac) = text.split_once(['.', ',']).unwrap_or((text, "0"));
        let frac: String = frac.chars().chain("000000".chars()).take(6).collect();
        Some(
            secs.parse::<u64>()
                .ok()?
                .saturating_mul(1_000_000)
                .saturating_add(frac.parse().ok()?),
        )
    };
    let (started, ended) = (micros(parts.next()?)?, micros(parts.next()?)?);
    let code: i64 = parts.next()?.parse().ok()?;
    let command = parts.next().unwrap_or("").to_owned();
    let mut more = Map::new();
    more.insert("code".to_owned(), json!(code));
    more.insert("line".to_owned(), json!(command));
    Some(Span {
        id,
        at: started / 1000,
        kind: "shell".to_owned(),
        name: command,
        ns: ended.saturating_sub(started).saturating_mul(1000),
        more,
    })
}

/// One line of the trace file as a record.
#[must_use]
pub fn parse(line: &str) -> Option<Span> {
    if line.starts_with("S\t") {
        return shell_line(line);
    }
    let Value::Object(mut map) = serde_json::from_str(line).ok()? else {
        return None;
    };
    let mut text = |key: &str| match map.remove(key) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    };
    let (id, kind, name) = (text("id")?, text("kind")?, text("name").unwrap_or_default());
    let at = map.remove("at").and_then(|v| v.as_u64())?;
    let ns = map.remove("ns").and_then(|v| v.as_u64()).unwrap_or(0);
    Some(Span {
        id,
        at,
        kind,
        name,
        ns,
        more: map,
    })
}

/// Everything one line led to, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: String,
    pub spans: Vec<Span>,
}

impl Request {
    /// The line as it was typed.
    #[must_use]
    pub fn line(&self) -> &str {
        self.spans
            .iter()
            .map(|s| s.text("line"))
            .find(|l| !l.is_empty())
            .unwrap_or("")
    }

    /// When it started, in milliseconds since 1970.
    #[must_use]
    pub fn at(&self) -> u64 {
        self.spans.iter().map(|s| s.at).min().unwrap_or(0)
    }

    /// From the first thing started to the last thing ended.
    #[must_use]
    pub fn ns(&self) -> u64 {
        let end = self.spans.iter().map(Span::end).max().unwrap_or(0);
        let whole = end.saturating_sub(self.at()).saturating_mul(1_000_000);
        // A line that took under a millisecond is the sum of its parts.
        whole.max(self.spans.iter().map(|s| s.ns).max().unwrap_or(0))
    }

    /// Tokens the model read and wrote for it.
    #[must_use]
    pub fn tokens(&self) -> (u64, u64) {
        let sum = |key: &str| self.spans.iter().filter_map(|s| s.number(key)).sum();
        (sum("in"), sum("out"))
    }

    /// The lane it took, in one word: shell, math, fix, action, pick, agent.
    #[must_use]
    pub fn lane(&self) -> &'static str {
        let has = |kind: &str| self.spans.iter().any(|s| s.kind == kind);
        let acted = has("step") || has("mcp") || has("set") || has("check");
        if has("model") || has("tool") {
            "agent"
        } else if has("pick") && acted {
            "pick"
        } else if acted {
            "action"
        } else if has("math") {
            "math"
        } else if self
            .spans
            .iter()
            .any(|s| s.kind == "gate" && s.name.starts_with("fix"))
        {
            "fix"
        } else if has("pick") {
            "agent"
        } else {
            "shell"
        }
    }

    /// Whether something in it failed.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.spans.iter().any(|s| {
            s.more.get("ok") == Some(&Value::Bool(false))
                || s.more
                    .get("code")
                    .and_then(Value::as_i64)
                    .is_some_and(|c| c != 0)
        })
    }
}

/// The trace as requests, oldest first: records with one id together, each
/// in the order its work started.
#[must_use]
pub fn requests(text: &str) -> Vec<Request> {
    let mut all: Vec<Request> = Vec::new();
    let mut place: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for span in text.lines().rev().take(MAX_READ).filter_map(parse) {
        if let Some(i) = place.get(&span.id).copied() {
            if let Some(r) = all.get_mut(i) {
                r.spans.push(span);
            }
        } else {
            place.insert(span.id.clone(), all.len());
            all.push(Request {
                id: span.id.clone(),
                spans: vec![span],
            });
        }
    }
    for r in &mut all {
        r.spans.reverse();
        r.spans.sort_by_key(|s| s.at);
    }
    all.sort_by_key(Request::at);
    all
}

/// The trace on disk as requests.
#[must_use]
pub fn load() -> Vec<Request> {
    requests(&std::fs::read_to_string(file()).unwrap_or_default())
}

/// A duration the way a person says it: 310 ns, 0.3 ms, 42 ms, 1.2 s, 2 min,
/// 4.1 h.
#[must_use]
pub fn span_of(ns: u64) -> String {
    match ns {
        0..=999 => format!("{ns} ns"),
        1_000..=99_999 => format!("{} µs", ns / 1000),
        100_000..=9_999_999 => {
            let tenths = ns / 100_000;
            format!("{}.{} ms", tenths / 10, tenths % 10)
        }
        10_000_000..=999_999_999 => format!("{} ms", ns / 1_000_000),
        1_000_000_000..=119_999_999_999 => {
            let tenths = ns / 100_000_000;
            format!("{}.{} s", tenths / 10, tenths % 10)
        }
        120_000_000_000..=7_199_999_999_999 => format!("{} min", ns / 60_000_000_000),
        _ => {
            let tenths = ns / 360_000_000_000;
            format!("{}.{} h", tenths / 10, tenths % 10)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_reads_back() {
        let line = r#"{"id":"a","at":1000,"kind":"gate","name":"shell","ns":250000,"line":"ls -la","why":"a command"}"#;
        let span = parse(line).unwrap_or_else(|| Span {
            id: String::new(),
            at: 0,
            kind: String::new(),
            name: String::new(),
            ns: 0,
            more: Map::new(),
        });
        assert_eq!(
            (span.id.as_str(), span.at, span.kind.as_str(), span.ns),
            ("a", 1000, "gate", 250_000)
        );
        assert_eq!(
            (span.text("line"), span.text("why")),
            ("ls -la", "a command")
        );
        assert_eq!(parse("not json"), None);
    }

    #[test]
    fn the_prompts_own_line_reads_back() {
        let span =
            parse("S\t17.5\t1796867000.250000\t1796867001.750000\t2\tgrep -r x .\twith a tab");
        let span = span.map(|s| {
            (
                s.id,
                s.at,
                s.ns,
                s.kind,
                s.name,
                s.more.get("code").cloned(),
            )
        });
        assert_eq!(
            span,
            Some((
                "17.5".to_owned(),
                1_796_867_000_250,
                1_500_000_000,
                "shell".to_owned(),
                "grep -r x .\twith a tab".to_owned(),
                Some(json!(2))
            ))
        );
    }

    #[test]
    fn records_of_one_line_are_one_request() {
        let text = concat!(
            r#"{"id":"a","at":1000,"kind":"gate","name":"talk","ns":300000,"line":"turn off my tv"}"#,
            "\n",
            r#"{"id":"b","at":1500,"kind":"gate","name":"shell","ns":200000,"line":"ls"}"#,
            "\n",
            r#"{"id":"a","at":1001,"kind":"match","name":"tv-off","ns":200000}"#,
            "\n",
            r#"{"id":"a","at":1002,"kind":"step","name":"tv power off","ns":310000000,"code":0}"#,
            "\n",
            "S\tb\t1.500000\t1.512000\t0\tls\n",
        );
        let all = requests(text);
        let seen: Vec<(&str, &str, usize, &str)> = all
            .iter()
            .map(|r| (r.id.as_str(), r.line(), r.spans.len(), r.lane()))
            .collect();
        assert_eq!(
            seen,
            [
                ("a", "turn off my tv", 3, "action"),
                ("b", "ls", 2, "shell")
            ]
        );
        assert_eq!(all.first().map(Request::ns), Some(312_000_000));
        assert_eq!(all.first().map(Request::failed), Some(false));
    }

    #[test]
    fn durations_read_like_speech() {
        let said: Vec<String> = [
            310,
            4_300,
            300_000,
            42_000_000,
            1_240_000_000,
            180_000_000_000,
        ]
        .into_iter()
        .map(span_of)
        .collect();
        assert_eq!(
            said,
            ["310 ns", "4 µs", "0.3 ms", "42 ms", "1.2 s", "3 min"]
        );
    }
}

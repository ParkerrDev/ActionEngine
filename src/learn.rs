//! Learning: what the agent did for a request becomes an action, so that
//! the same request costs no model by its third use; and the action store
//! as the model may search, read and write it when it asks (`use actions`).
//!
//! Nothing here enters a prompt by itself. What is learned is a record in
//! `learned.act`, in the same form as the actions that ship with bs, and
//! it is found the way they are: by the words of a request.

use crate::actions::{Action, Store, fold};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The file learned actions are kept in. It is read last, so a record in
/// it replaces one of the same name from anywhere else.
pub const LEARNED: &str = "learned.act";
/// The longest request that is learned from, in words.
const MAX_WORDS: usize = 16;
/// The most steps a learned action has.
const MAX_STEPS: usize = 4;
/// The longest step, in bytes.
const MAX_STEP: usize = 300;
/// How much longer than what the commands printed an answer may be and
/// still count as saying only that.
const MAX_ANSWER: usize = 240;
/// The most a command prints, in lines and in bytes, for it to be the
/// answer to a question: a listing the answer was read off is not.
const BRIEF_LINES: usize = 3;
const BRIEF: usize = 240;
/// What a request is told the second time it is asked, when the first
/// time's doing could not be kept.
pub const AGAIN: &str = "[Asked here before. If sh alone can do it, do it that way. To change something, change it. To tell something, end with one command that prints just the answer, and say what it printed, nothing more.]";
/// Requests remembered while they wait to be seen a second time.
const MAX_WAITING: usize = 500;
/// The most of a command's output kept to compare an answer with.
pub const MAX_OUT: usize = 4000;

/// Whether bs learns from what it does: `BS_LEARN=off` leaves every
/// request as new as the first time, which is what a benchmark measures.
#[must_use]
pub fn on() -> bool {
    !crate::util::var("LEARN").is_ok_and(|v| v == "off")
}

/// The most slot values kept as having worked.
const MAX_SAID: usize = 4000;

/// Where the slot values that worked are kept: action, slot, value, how
/// often, a line each.
fn said_file() -> PathBuf {
    crate::util::xdg("XDG_STATE_HOME", ".local/state").join("brainshell/said.tsv")
}

/// Notes that an action worked with this value for a slot: said again
/// with a slip in it or a word more, it is taken for this value.
pub fn worked(action: &str, slot: &str, value: &str) {
    let value = value.trim();
    if value.is_empty() || value.contains(['\t', '\n']) || !on() {
        return;
    }
    let path = said_file();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut rows: Vec<(String, u32)> = Vec::new();
    let key = format!("{action}\t{slot}\t{value}");
    let mut seen = false;
    for line in text.lines().take(MAX_SAID) {
        let Some((row, count)) = line.rsplit_once('\t') else {
            continue;
        };
        let count: u32 = count.parse().unwrap_or(1);
        if row == key {
            seen = true;
            rows.push((row.to_owned(), count.saturating_add(1)));
        } else {
            rows.push((row.to_owned(), count));
        }
    }
    if !seen {
        rows.push((key, 1));
    }
    let mut out = String::new();
    for (row, count) in rows.iter().skip(rows.len().saturating_sub(MAX_SAID)) {
        let _ = writeln!(out, "{row}\t{count}");
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, out);
}

/// The value that worked for this slot of this action before which what
/// is said now can be taken for.
#[must_use]
pub fn vouched(action: &str, slot: &str, said: &str) -> Option<String> {
    if cfg!(test) || !on() {
        return None;
    }
    let text = std::fs::read_to_string(said_file()).ok()?;
    let values: Vec<&str> = text
        .lines()
        .take(MAX_SAID)
        .filter_map(|l| {
            let mut f = l.split('\t');
            (f.next() == Some(action) && f.next() == Some(slot))
                .then(|| f.next())
                .flatten()
        })
        .collect();
    crate::fuzzy::nearest(said, values.into_iter()).map(str::to_owned)
}

/// Whether an action has worked before with a value for a slot of its
/// own: a short way of asking for it is then likelier it than not.
#[must_use]
pub fn has_worked(action: &str) -> bool {
    if cfg!(test) || !on() {
        return false;
    }
    std::fs::read_to_string(said_file()).is_ok_and(|text| {
        text.lines()
            .take(MAX_SAID)
            .any(|l| l.split('\t').next() == Some(action))
    })
}

/// One thing the agent did in a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Did {
    /// The tool: sh, read, edit, find, use.
    pub tool: String,
    /// For sh, the command.
    pub line: String,
    pub ok: bool,
    /// The start of what it printed.
    pub out: String,
    /// For use, the name asked for (`mcp/server/tool`) is `line` and
    /// these are its arguments, as JSON.
    pub args: String,
}

impl Did {
    /// The server and tool of an MCP call that was made (not a listing, and
    /// not a question about a tool's arguments).
    fn call(&self) -> Option<(&str, &str)> {
        let rest = self.line.trim_matches('/').strip_prefix("mcp/")?;
        let (server, tool) = rest.split_once('/')?;
        (self.tool == "use" && !tool.is_empty() && !tool.ends_with('?') && !tool.contains('/'))
            .then_some((server, tool))
    }

    /// Whether this only looked: a read, a search, a command that changes
    /// nothing, a skill or a listing opened, a tool that reports.
    fn looked(&self, safe: &[String]) -> bool {
        match self.tool.as_str() {
            "sh" => looks(&self.line, safe),
            "use" => self.call().is_none_or(|(_, tool)| {
                const REPORTS: &[&str] = &[
                    "audit", "catalog", "describe", "devices", "find", "get", "list", "lookup",
                    "query", "read", "search", "show", "state", "status",
                ];
                tool.split(['_', '-']).any(|part| REPORTS.contains(&part))
                    || self.args.contains("\"dry_run\":true")
                    || self.args.contains("\"dry_run\": true")
            }),
            _ => true,
        }
    }

    /// This as a step of an action: `run LINE` or `call SERVER TOOL JSON`.
    fn step(&self) -> Option<String> {
        if self.tool == "sh" {
            return Some(format!("run {}", self.line));
        }
        let (server, tool) = self.call()?;
        let args: Value = serde_json::from_str(&self.args).unwrap_or(Value::Null);
        let args = if args.is_null() { json!({}) } else { args };
        Some(format!("call {server} {tool} {args}"))
    }

    fn fits(&self) -> bool {
        self.line.len() <= MAX_STEP
            && self.args.len() <= MAX_STEP.saturating_mul(2)
            && !self.line.contains('\n')
            && !self.line.contains("sudo")
    }
}

/// What the model is asked after a turn that did its work between tries
/// that failed: which of its calls a second doing needs.
pub const DISTILL: &str = "[That request is done. So that it can be done again with no model, write the fewest steps that do it from scratch, taken from your calls above that worked, one a line and nothing else: `run <the sh command exactly as you ran it>` or `call <server> <tool> <its args as JSON>`. Leave out looking around and what failed. If it cannot be repeated that way, write: none]";

/// Whether a turn is worth asking the model about ([`DISTILL`]): it
/// changed something with commands or tool calls, and [`body`] could not
/// say by itself which of them did the work.
#[must_use]
pub fn tangled(request: &str, did: &[Did], safe: &[String]) -> bool {
    let words = request.split_whitespace().count();
    words > 0
        && words <= MAX_WORDS
        && !request.contains('\n')
        && did
            .iter()
            .all(|d| matches!(d.tool.as_str(), "sh" | "read" | "find" | "use"))
        && did.iter().any(|d| d.ok && !d.looked(safe))
}

/// The steps the model named ([`DISTILL`]), when each of them is a call
/// that was really made in the turn and worked: nothing it made up is
/// kept. `None` when it named none, too many, or one that was not made.
#[must_use]
pub fn distilled(answer: &str, did: &[Did]) -> Option<Vec<String>> {
    let lines: Vec<&str> = answer
        .lines()
        .map(|l| l.trim().trim_matches('`').trim())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() || lines.len() > MAX_STEPS {
        return None;
    }
    let made: Vec<String> = did
        .iter()
        .filter(|d| d.ok && d.fits())
        .filter_map(Did::step)
        .collect();
    let same = |a: &str, b: &str| match (a.split_once(' '), b.split_once(' ')) {
        (Some(("call", a)), Some(("call", b))) => {
            let part = |s: &str| {
                let mut it = s.splitn(3, ' ');
                let (server, tool) = (it.next()?.to_owned(), it.next()?.to_owned());
                let args: Value = serde_json::from_str(it.next().unwrap_or("{}")).ok()?;
                Some((server, tool, args))
            };
            part(a).is_some() && part(a) == part(b)
        }
        _ => a == b,
    };
    lines
        .iter()
        .map(|line| made.iter().find(|m| same(line, m)).cloned())
        .collect()
}

/// The steps a served request comes to, when it can be learned: the
/// commands that did the work, without the looking around before them.
/// `None` when the turn was more than commands (an edit, a skill), when a
/// command failed last, or when the answer said more than the commands
/// printed (a summary cannot be replayed).
#[must_use]
pub fn body(request: &str, did: &[Did], answer: &str, safe: &[String]) -> Option<Vec<String>> {
    let words = request.split_whitespace().count();
    if words == 0 || words > MAX_WORDS || request.contains('\n') {
        return None;
    }
    if did
        .iter()
        .any(|d| !matches!(d.tool.as_str(), "sh" | "read" | "find" | "use"))
    {
        return None;
    }
    // What can be a step: a command, or a call of an MCP tool.
    let ran: Vec<&Did> = did
        .iter()
        .filter(|d| d.tool == "sh" || d.call().is_some())
        .collect();
    let last = ran.last().filter(|d| d.ok)?;
    let worked: Vec<&Did> = ran.iter().copied().filter(|d| d.ok).collect();
    let change = worked.iter().position(|d| !d.looked(safe));
    // A turn that got there between failed tries, or opened a skill on
    // the way, does not say by itself which calls did the work.
    let straight = did
        .iter()
        .all(|d| d.ok && (d.tool != "use" || d.call().is_some()));
    if change.is_some() && !straight {
        return None;
    }
    let steps: Vec<&Did> = match change {
        Some(first) => worked.get(first..).unwrap_or_default().to_vec(),
        None => vec![*last],
    };
    if steps.len() > MAX_STEPS || !steps.iter().all(|d| d.fits()) {
        return None;
    }
    // A question, or looking only: the answer has to be what was printed,
    // and what was printed has to be an answer, not a page to read it off.
    if (change.is_none() || crate::actions::asks(request))
        && !(last.tool == "sh" && brief(&last.out) && says_only(request, answer, last))
    {
        return None;
    }
    steps.iter().map(|d| d.step()).collect()
}

/// Whether an answer says no more than the output it was made from: it is
/// short, every number in it is in the output, and so is every name in it
/// (a file, a path, an address) that the request did not give. An answer
/// that names `large.bin` over a command that printed `.` was thought
/// out, not printed: the command alone would not answer the next time.
/// A number in a piece of the command the answer quotes (`head -1`) is
/// the command's, not an answer: it is not looked for in the output.
fn says_only(request: &str, answer: &str, last: &Did) -> bool {
    let out = last.out.as_str();
    if answer.len() > MAX_ANSWER.saturating_add(out.len()) {
        return false;
    }
    // Every second piece between backticks is a quotation.
    let unquoted: Vec<&str> = answer
        .split('`')
        .enumerate()
        .filter(|(at, piece)| at % 2 == 0 || !last.line.contains(piece.trim()))
        .map(|(_, piece)| piece)
        .collect();
    let numbers = unquoted
        .iter()
        .flat_map(|piece| piece.split(|c: char| !c.is_ascii_digit() && c != '.'))
        .map(|n| n.trim_matches('.'))
        .filter(|n| !n.is_empty())
        .all(|n| out.contains(n));
    numbers
        && answer
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| name_like(w))
            .all(|w| out.contains(w) || request.contains(w))
}

/// Whether a word names something: letters with a `.`, `/` or `_` between
/// them, as a file, a path or an address has. A number is not a name.
fn name_like(word: &str) -> bool {
    let joined = word
        .char_indices()
        .filter(|(_, c)| matches!(c, '.' | '/' | '_'))
        .any(|(at, c)| {
            let before = word.get(..at).and_then(|w| w.chars().next_back());
            let after = word
                .get(at.saturating_add(c.len_utf8())..)
                .and_then(|w| w.chars().next());
            before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric)
        });
    joined && word.chars().any(char::is_alphabetic)
}

/// Whether a command only looks. Going to a folder first changes nothing.
fn looks(line: &str, safe: &[String]) -> bool {
    let rest = line
        .strip_prefix("cd ")
        .and_then(|l| l.split_once("&&"))
        .map_or(line, |(folder, rest)| {
            if folder.contains([';', '|', '$', '`']) {
                line
            } else {
                rest
            }
        });
    crate::policy::read_only(rest, safe)
}

/// Whether what a command printed is short enough to be an answer.
fn brief(out: &str) -> bool {
    out.len() <= BRIEF && out.lines().filter(|l| !l.trim().is_empty()).count() <= BRIEF_LINES
}

/// A request in the form two askings of it are compared in.
fn key(request: &str) -> String {
    let words: Vec<String> = request
        .split_whitespace()
        .map(|w| fold(w.trim_matches(|c: char| !c.is_alphanumeric() && c != '%')))
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ")
}

/// Where requests wait to be seen a second time.
fn waiting() -> PathBuf {
    crate::util::xdg("XDG_STATE_HOME", ".local/state").join("brainshell/learn.jsonl")
}

fn read_waiting() -> Vec<Value> {
    std::fs::read_to_string(waiting())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn write_waiting(entries: &[Value]) {
    let from = entries.len().saturating_sub(MAX_WAITING);
    let mut text = String::new();
    for e in entries.get(from..).unwrap_or_default() {
        let _ = writeln!(text, "{e}");
    }
    let path = waiting();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

/// Notes that a request was served with these steps, for the next time
/// it is asked in this folder: see [`remembered`].
pub fn served(request: &str, folder: &Path, steps: &[String]) {
    // A path into this folder is written from this folder.
    let here = folder.display().to_string();
    let inside = format!("{here}/");
    let steps: Vec<String> = steps
        .iter()
        .map(|s| s.replace(&inside, "").replace(&here, "."))
        // It is run from this folder: going to it first says nothing.
        .map(|s| {
            s.strip_prefix("run cd . && ")
                .map_or(s.clone(), |rest| format!("run {rest}"))
        })
        .collect();
    if let Some(mut wait) = Waiting::of(request, folder) {
        wait.remember(&json!({"do": steps}));
    }
}

/// Notes that a request was served with tools in a way that cannot be
/// kept (an edit, a page the answer was read off). The next asking is told
/// so once ([`again`], [`AGAIN`]): by its third use it can be an action.
pub fn unkept(request: &str, folder: &Path) {
    if request.split_whitespace().count() > MAX_WORDS || request.contains('\n') {
        return;
    }
    if let Some(mut wait) = Waiting::of(request, folder) {
        // Told once: a request that still cannot be kept is left alone.
        let told = wait.earlier().is_some_and(|did| did.get("again").is_some());
        wait.remember(&json!({"again": !told}));
    }
}

/// Whether this request was served here the time before in a way that
/// could not be kept, and has not been told so yet.
#[must_use]
pub fn again(request: &str, folder: &Path) -> bool {
    Waiting::of(request, folder).is_some_and(|wait| {
        wait.earlier().and_then(|did| did.get("again")) == Some(&Value::Bool(true))
    })
}

/// The steps this request was served with the time before, in this
/// folder. Run again and working, they are the request's action
/// ([`promote`]); failing, they are forgotten ([`forget`]).
#[must_use]
pub fn remembered(request: &str, folder: &Path) -> Option<Vec<String>> {
    let wait = Waiting::of(request, folder)?;
    let did = wait.earlier()?;
    if let Some(steps) = did.get("do") {
        return serde_json::from_value(steps.clone()).ok();
    }
    // As it was kept before a step could be a tool call: shell lines.
    let lines: Vec<String> = serde_json::from_value(did.get("steps")?.clone()).ok()?;
    Some(lines.iter().map(|l| format!("run {l}")).collect())
}

/// Steps (`run LINE`, `call SERVER TOOL JSON`) as an action without a
/// name of its own, to be run again.
#[must_use]
pub fn action_of(steps: &[String]) -> Option<Action> {
    let mut text = String::from("remembered\n");
    for step in steps {
        let _ = writeln!(text, "  {step}");
    }
    let (store, problems) = Store::parse(&text);
    let action = store.actions.into_iter().next()?;
    (problems.is_empty() && action.steps.len() == steps.len()).then_some(action)
}

/// Stops waiting for a request to come again.
pub fn forget(request: &str, folder: &Path) {
    if let Some(mut wait) = Waiting::of(request, folder) {
        wait.forget();
        write_waiting(&wait.entries);
    }
}

/// Makes the request an action with these steps, which belongs to this
/// folder unless that is the home folder. Its name.
#[must_use]
pub fn promote(request: &str, folder: &Path, steps: &[String]) -> Option<String> {
    let mut wait = Waiting::of(request, folder)?;
    let (store, _) = crate::act::load();
    let name = fresh_name(&store, request);
    let mut text = format!("{name}\n  say {}\n", phrase_of(request)?);
    if folder != crate::util::home() {
        let _ = writeln!(text, "  in {}", folder.display());
    }
    for step in steps {
        let _ = writeln!(text, "  {step}");
    }
    wait.learned(&store, &text)
}

/// Notes that the model picked this action for a request and it worked.
/// The second time it picks the same one, the request's words become one
/// more way to say the action: its name is returned.
#[must_use]
pub fn picked(request: &str, folder: &Path, action: &str) -> Option<String> {
    let mut wait = Waiting::of(request, folder)?;
    let what = json!({"pick": action});
    if wait.earlier() != Some(&what) {
        wait.remember(&what);
        return None;
    }
    let (store, _) = crate::act::load();
    let text = format!("{action}\n  say {}\n", phrase_of(request)?);
    wait.learned(&store, &text)
}

/// A request among those waiting to be seen a second time.
struct Waiting {
    entries: Vec<Value>,
    key: String,
    place: String,
}

impl Waiting {
    fn of(request: &str, folder: &Path) -> Option<Self> {
        let key = key(request);
        (!key.is_empty()).then(|| Self {
            entries: read_waiting(),
            key,
            place: folder.display().to_string(),
        })
    }

    fn same(&self, e: &Value) -> bool {
        e.get("key").and_then(Value::as_str) == Some(self.key.as_str())
            && e.get("folder").and_then(Value::as_str) == Some(self.place.as_str())
    }

    /// What was done for it the time before.
    fn earlier(&self) -> Option<&Value> {
        self.entries
            .iter()
            .find(|e| self.same(e))
            .and_then(|e| e.get("did"))
    }

    fn forget(&mut self) {
        let (key, place) = (self.key.clone(), self.place.clone());
        self.entries.retain(|e| {
            e.get("key").and_then(Value::as_str) != Some(key.as_str())
                || e.get("folder").and_then(Value::as_str) != Some(place.as_str())
        });
    }

    fn remember(&mut self, did: &Value) {
        self.forget();
        self.entries.push(
            json!({"key": self.key, "folder": self.place, "did": did, "at": crate::util::now()}),
        );
        write_waiting(&self.entries);
    }

    /// Writes the record and stops waiting. The name written.
    fn learned(&mut self, store: &Store, record: &str) -> Option<String> {
        let names = write(store, record).ok()?;
        self.forget();
        write_waiting(&self.entries);
        names.into_iter().next()
    }
}

/// The request as a phrase: its words as they are compared, when none of
/// them would mean something else in a phrase.
fn phrase_of(request: &str) -> Option<String> {
    let words: Vec<String> = request
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| matches!(c, '?' | '!' | ',' | '"' | ';' | ':'))
                .trim_end_matches('.')
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let plain = !words.is_empty()
        && words
            .iter()
            .all(|w| !w.contains(['(', ')', '[', ']', '{', '}', '|', '#']) && !w.starts_with('/'));
    plain.then(|| words.join(" "))
}

/// A name for a new action: the request's telling words, and a number
/// when that name is taken.
fn fresh_name(store: &Store, request: &str) -> String {
    let mut words: Vec<String> = request
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(char::is_ascii_alphanumeric)
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty() && !crate::actions::filler(w))
        .take(5)
        .collect();
    if words.is_empty() {
        words.push("learned".to_owned());
    }
    let base = words.join("-");
    (1u32..1000)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            }
        })
        .find(|name| store.find(name).is_none())
        .unwrap_or(base)
}

/// Writes records into the learned file: a whole action replaces the one
/// of its name, and a record of `say` lines alone adds ways to say an
/// action there is. The names written.
///
/// # Errors
/// What is wrong with the text, in words the model can act on.
pub fn write(store: &Store, text: &str) -> Result<Vec<String>, String> {
    let (new, problems) = Store::parse(text);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    if new.actions.is_empty() {
        return Err(
            "no record: write the name on a line, then its fields indented (say, run, check)"
                .to_owned(),
        );
    }
    for a in &new.actions {
        check_record(store, a)?;
    }
    let path = crate::act::dir().join(LEARNED);
    let (mut learned, _) = Store::parse(&std::fs::read_to_string(&path).unwrap_or_default());
    let names: Vec<String> = new.actions.iter().map(|a| a.name.clone()).collect();
    learned.merge(new);
    std::fs::create_dir_all(crate::act::dir()).map_err(|e| e.to_string())?;
    let part = path.with_extension("bs.part");
    std::fs::write(&part, learned.save()).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(names)
}

fn check_record(store: &Store, a: &Action) -> Result<(), String> {
    let named = !a.name.is_empty()
        && a.name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !named {
        return Err(format!(
            "{:?} is no name: letters, digits and - only, on a line of its own",
            a.name
        ));
    }
    if a.phrases.is_empty() {
        return Err(format!("{} has no say line", a.name));
    }
    if a.steps.is_empty() && store.find(&a.name).is_none() {
        return Err(format!(
            "{} has no run line, and there is no action of that name to add its say lines to",
            a.name
        ));
    }
    Ok(())
}

/// Takes a record out of the learned file. Whether it was there.
#[must_use]
pub fn remove(name: &str) -> bool {
    let path = crate::act::dir().join(LEARNED);
    let (mut learned, _) = Store::parse(&std::fs::read_to_string(&path).unwrap_or_default());
    let before = learned.actions.len();
    learned.actions.retain(|a| a.name != name);
    if learned.actions.len() == before {
        return false;
    }
    std::fs::write(&path, learned.save()).is_ok()
}

/// One action as its record.
#[must_use]
pub fn record(action: &Action) -> String {
    Store::of(vec![action.clone()]).save()
}

/// `use actions ...`: the store as the model sees it when it asks.
/// `parts` are the words after `actions`.
#[must_use]
pub fn used(parts: &[&str], args: &Value) -> String {
    let (store, _) = crate::act::load();
    let arg = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("");
    // The one thing said, under whatever key it was given: "words",
    // "query", "name", or the arguments as a bare string.
    let any = || {
        args.as_str().unwrap_or_else(|| {
            args.as_object()
                .and_then(|o| o.values().find_map(Value::as_str))
                .unwrap_or("")
        })
    };
    // Said in one piece, the way the tool's line reads (`use name [args]`):
    // the name `actions`, and `read zebra-count` as its arguments.
    if parts.is_empty()
        && let Some(said) = args.as_str().map(str::trim).filter(|s| !s.is_empty())
    {
        let said = said.strip_prefix("actions/").unwrap_or(said);
        let (verb, rest) = said
            .split_once(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or((said, ""));
        return if ["search", "read", "write", "remove"].contains(&verb) {
            used(&[verb], &Value::String(rest.trim().to_owned()))
        } else if said == "help" {
            used(&[], &Value::Null)
        } else {
            used(&["read"], &Value::String(said.to_owned()))
        };
    }
    match parts {
        [] => format!(
            "{} actions: requests bs serves with no model. Call use again with the name actions and one of these as args: `search WORDS` finds some, `read NAME` shows one's record, `write RECORD` adds or replaces one, `remove NAME` takes a learned one out. A record is the name on a line, then indented lines: say (ways to ask: (a|b) a choice, [x] optional, {{slot}}), run (a shell line; slots arrive as $variables), check (shell lines that succeed when it worked). For one:\n{EXAMPLE}",
            store.actions.len()
        ),
        ["search"] if arg("words").is_empty() => search(&store, any()),
        ["search"] => search(&store, arg("words")),
        ["read"] => {
            let name = any();
            store.find(name).map_or_else(
                || format!("error: no action called {name}; the args `search WORDS` find them"),
                |(_, a)| record(a),
            )
        }
        ["search", words] => search(&store, words),
        ["write"] => {
            let text = if arg("text").is_empty() { any() } else { arg("text") };
            match write(&store, &laid_out(text)) {
                Ok(names) => format!("written: {}", names.join(", ")),
                Err(why) => format!("error: {why}. A record is laid out like this:\n{EXAMPLE}"),
            }
        }
        // The name in the call's name, or in its arguments, as with read.
        ["remove", name] => removed(name),
        ["remove"] => removed(any()),
        ["read", name] | [name] => store.find(name).map_or_else(
            || format!("error: no action called {name}; the args `search WORDS` find them"),
            |(_, a)| record(a),
        ),
        _ => "error: the name actions, with args `search WORDS`, `read NAME`, `write RECORD` or `remove NAME`".to_owned(),
    }
}

/// A record as the model is shown one.
const EXAMPLE: &str =
    "write\ntea-timer\n  say (start|set) the tea timer\n  run sleep 240 && notify-send tea";

/// A record written on one line (`NAME say WORDS run COMMAND`), or with its
/// line ends spelled `\n`, laid out as the store reads one. Anything else
/// is left as it is, for the store to say what is wrong with it.
fn laid_out(text: &str) -> String {
    let text = text.trim();
    if text.contains('\n') {
        return text.to_owned();
    }
    if text.contains("\\n") {
        return text.replace("\\n", "\n");
    }
    let Some((name, rest)) = text.split_once(" say ") else {
        return text.to_owned();
    };
    let Some((say, run)) = rest.split_once(" run ") else {
        return text.to_owned();
    };
    if name.split_whitespace().count() != 1 {
        return text.to_owned();
    }
    format!(
        "{}\n  say {}\n  run {}\n",
        name.trim(),
        say.trim(),
        run.trim()
    )
}

/// `actions/remove`: what the model is told of it.
fn removed(name: &str) -> String {
    if remove(name) {
        format!("removed {name}")
    } else {
        format!("error: no learned action called {name}")
    }
}

fn search(store: &Store, words: &str) -> String {
    if words.trim().is_empty() {
        return "error: search for what? args: `search WORDS`".to_owned();
    }
    let mut out = String::new();
    // A search that was asked for looks at what was learned too.
    let all = Store::of(store.actions.clone());
    let mut found: Vec<usize> = all
        .nearest(words, None, 8)
        .into_iter()
        .map(|(i, _)| i)
        .collect();
    // A part of a name or of a phrase finds it too: `zebra` is in
    // `zebra-count` and in "count the zebras".
    let parts: Vec<String> = words
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|w| w.len() >= 3)
        .collect();
    for (i, a) in all.actions.iter().enumerate() {
        let holds = |text: &str| parts.iter().any(|p| text.to_lowercase().contains(p));
        if found.len() < 8
            && !found.contains(&i)
            && (holds(&a.name) || a.say.iter().any(|s| holds(s)))
        {
            found.push(i);
        }
    }
    for i in found {
        if let Some(a) = all.actions.get(i) {
            let phrase = a.say.first().map_or("", String::as_str);
            let _ = writeln!(out, "{}: {phrase}", a.name);
        }
    }
    if out.is_empty() {
        "no action is said with those words".to_owned()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(line: &str, ok: bool, out: &str) -> Did {
        Did {
            args: String::new(),
            tool: "sh".to_owned(),
            line: line.to_owned(),
            ok,
            out: out.to_owned(),
        }
    }

    fn safe() -> Vec<String> {
        ["ls", "cat", "wc", "grep"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    #[test]
    fn an_answer_is_kept_only_when_it_was_printed() {
        let asked = "which file in this folder is the biggest";
        assert!(says_only(
            asked,
            "`large.bin` is the biggest.",
            &sh("ls", true, "large.bin")
        ));
        assert!(says_only(
            asked,
            "large.bin, at 9000 bytes.",
            &sh("ls", true, "9000 large.bin")
        ));
        // Thought out over an output that does not say it.
        assert!(!says_only(
            asked,
            "`large.bin` is the biggest.",
            &sh("ls", true, ".")
        ));
        assert!(!says_only(
            asked,
            "large.bin, at 9000 bytes.",
            &sh("ls", true, "large.bin")
        ));
        // A name the request itself gave is no news.
        assert!(says_only(
            "how many lines are in notes.txt",
            "notes.txt has 3 lines.",
            &sh("ls", true, "3")
        ));
        assert!(name_like("src/main.rs"));
        assert!(name_like("large.bin"));
        assert!(!name_like("3.5"));
        assert!(!name_like("done."));
        assert!(!name_like("biggest"));
        // It may say which command it was: `head -1` is not an answer.
        let ran = sh("ls -S | head -1", true, "large.bin");
        let said =
            "The biggest file is `large.bin`. `ls -S` sorted them and `head -1` took the top.";
        assert!(says_only(asked, said, &ran));
        assert!(!says_only(asked, "`large.bin`, the 1 of 3 files.", &ran));
    }
    #[test]
    fn the_work_is_kept_and_the_looking_around_is_not() {
        let did = [
            sh("ls", true, "a b"),
            sh("mkdir -p out", true, ""),
            sh("cp a out/", true, ""),
        ];
        assert_eq!(
            body("copy a into out", &did, "Done.", &safe()),
            Some(vec![
                "run mkdir -p out".to_owned(),
                "run cp a out/".to_owned()
            ])
        );
        // Looking only: the last look is the answer.
        let did = [
            sh("ls", true, "notes.txt"),
            sh("wc -l notes.txt", true, "3 notes.txt"),
        ];
        assert_eq!(
            body(
                "how many lines are in notes.txt",
                &did,
                "It has 3 lines.",
                &safe()
            ),
            Some(vec!["run wc -l notes.txt".to_owned()])
        );
    }

    #[test]
    fn what_cannot_be_replayed_is_not_learned() {
        let looked = [sh("cat README.md", true, "bs is a shell")];
        let long = "It is a shell. ".repeat(40);
        assert_eq!(body("what is this project", &looked, &long, &safe()), None);
        // A number the command did not print was worked out by the model.
        assert_eq!(
            body("how many words", &looked, "There are 17.", &safe()),
            None
        );
        let failed = [sh("make", false, "error")];
        assert_eq!(body("build it", &failed, "It failed.", &safe()), None);
        let edited = [Did {
            tool: "edit".to_owned(),
            line: String::new(),
            ok: true,
            out: String::new(),
            args: String::new(),
        }];
        assert_eq!(body("fix the typo", &edited, "Fixed.", &safe()), None);
        assert_eq!(body("", &looked, "x", &safe()), None);
        // A page the answer was read off is not the answer.
        let listed = [sh(
            "ls -la",
            true,
            "total 20\n-rw-r--r-- 1 u u 9000 large.bin\n-rw-r--r-- 1 u u 500 middle.bin\n-rw-r--r-- 1 u u 100 small.bin\n",
        )];
        assert_eq!(
            body(
                "which file is the biggest",
                &listed,
                "large.bin, 9000 bytes.",
                &safe()
            ),
            None
        );
        // Going to the folder first is still only looking.
        let went = [
            sh("cd /w && ls -la table.txt", true, "table.txt"),
            sh("cd /w && sed -i s/:/-/ table.txt", true, ""),
        ];
        assert_eq!(
            body("swap the colons in the table", &went, "Done.", &safe()),
            Some(vec!["run cd /w && sed -i s/:/-/ table.txt".to_owned()])
        );
        let one = [sh("ls -S | head -n 1", true, "large.bin\n")];
        assert_eq!(
            body("which file is the biggest", &one, "large.bin.", &safe()),
            Some(vec!["run ls -S | head -n 1".to_owned()])
        );
    }

    #[test]
    fn a_request_is_compared_by_its_folded_words() {
        assert_eq!(
            key("How many lines are in Notes.txt?"),
            key("how many lines are in notes.txt")
        );
        assert_ne!(key("count lines"), key("count words"));
    }

    #[test]
    fn a_request_becomes_a_phrase_and_a_name() {
        assert_eq!(
            phrase_of("How many lines are in notes.txt?").as_deref(),
            Some("how many lines are in notes.txt")
        );
        assert_eq!(phrase_of("run (this) now"), None);
        let store = Store::default();
        assert_eq!(
            fresh_name(&store, "How many lines are in notes.txt?"),
            "how-many-lines-are-in"
        );
    }

    #[test]
    fn a_record_has_to_be_whole() {
        let (store, _) = Store::parse("tv-off\n  say turn off tv\n  run tv off\n");
        let (bad, _) = Store::parse("new one\n  say x\n  run y\n");
        let ok = |s: &Store| s.actions.first().map(|a| check_record(&store, a).is_ok());
        assert_eq!(ok(&bad), Some(false));
        let (alias, _) = Store::parse("tv-off\n  say kill the tv\n");
        assert_eq!(ok(&alias), Some(true));
        let (orphan, _) = Store::parse("nothing\n  say kill the tv\n");
        assert_eq!(ok(&orphan), Some(false));
    }

    fn used(name: &str, args: &str, ok: bool) -> Did {
        Did {
            tool: "use".to_owned(),
            line: name.to_owned(),
            ok,
            out: String::new(),
            args: args.to_owned(),
        }
    }

    #[test]
    fn a_tool_call_that_did_the_work_is_a_step() {
        let did = [used(
            "mcp/home/light",
            "{\"id\":\"strip\",\"rgb\":[0,0,255]}",
            true,
        )];
        assert_eq!(
            body("make the strip blue", &did, "Done.", &safe()),
            Some(vec![
                "call home light {\"id\":\"strip\",\"rgb\":[0,0,255]}".to_owned()
            ])
        );
        // A tool that reports is looking, and a listing is no step at all.
        let looked = [
            used("mcp/home/get_state", "{}", true),
            used("mcp", "", true),
        ];
        assert_eq!(body("make the strip blue", &looked, "Done.", &safe()), None);
        assert!(!tangled("make the strip blue", &looked, &safe()));
    }

    #[test]
    fn a_turn_with_failed_tries_is_asked_about_and_only_real_calls_are_kept() {
        let did = [
            used("mcp/home/light", "{\"id\":\"Strip\"}", false),
            sh("lamp --help", true, "usage"),
            used(
                "mcp/home/light",
                "{\"id\": \"strip\", \"rgb\": [0,0,255]}",
                true,
            ),
            sh("lamp red", true, ""),
        ];
        assert_eq!(body("make the strip blue", &did, "Done.", &safe()), None);
        assert!(tangled("make the strip blue", &did, &safe()));
        let said = "call home light {\"rgb\":[0,0,255],\"id\":\"strip\"}\n`run lamp red`\n";
        assert_eq!(
            distilled(said, &did),
            Some(vec![
                "call home light {\"id\":\"strip\",\"rgb\":[0,0,255]}".to_owned(),
                "run lamp red".to_owned()
            ])
        );
        // A step that was never made, or one that failed, keeps nothing.
        assert_eq!(distilled("run lamp blue", &did), None);
        assert_eq!(distilled("call home light {\"id\":\"Strip\"}", &did), None);
        assert_eq!(distilled("none", &did), None);
        assert_eq!(distilled("", &did), None);
    }

    #[test]
    fn remembered_steps_become_an_action_again() {
        let steps = vec![
            "run lamp red".to_owned(),
            "call home light {\"id\":\"strip\"}".to_owned(),
        ];
        assert_eq!(action_of(&steps).map(|a| a.steps.len()), Some(2));
        assert_eq!(action_of(&["walk the dog".to_owned()]), None);
    }
}

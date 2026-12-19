//! Finding the action a request means, and doing it.
//!
//! The store is the seed that ships with bs, then every `*.act` file in
//! `~/.local/share/actionshell/actions` (what bs learned, what the user wrote); a
//! later action of the same name replaces an earlier one. None of it is
//! ever sent to the model unasked.

use crate::actions::{Action, Step, Store};
use crate::slots::{World, resolve};
use crate::util::xdg;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The actions that ship with bs.
const SEED: &str = include_str!("../actions/seed.act");
/// The most store files read.
const MAX_FILES: usize = 64;
/// The most actions offered to the model to pick from.
pub const MAX_NEAR: usize = 8;
/// An action less like the request than this (of 1000) is not offered.
const NEAR_FLOOR: u32 = 250;
/// How long an effect may take to show before its check counts as failed.
const CHECK_FOR: Duration = Duration::from_secs(12);

/// An action with its slots resolved: ready to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub action: Action,
    /// The steps' environment: slot values by name.
    pub vars: Vec<(String, String)>,
}

/// What the store holds for a request.
#[derive(Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one is made for a request and taken apart at once"
)]
pub enum Found {
    /// One action, every slot resolved.
    Sure(Plan),
    /// No sure match, but these are close: the model picks one by number.
    Near(Vec<Action>),
    Nothing,
}

/// How a plan went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The exit status of the last step run.
    pub code: i32,
    /// Which step failed, counted from 0.
    pub failed: Option<usize>,
    /// Whether the action's check held; `None` when it has none or the
    /// steps failed first.
    pub checked: Option<bool>,
    /// The variables as the steps left them: the slots, and what `set`
    /// steps kept (what was there before, for taking it back).
    pub vars: Vec<(String, String)>,
}

/// Where the user's and the learned actions are kept.
#[must_use]
pub fn dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("actionshell/actions")
}

/// Where the programs the seed actions use are kept.
#[must_use]
pub fn bin() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("actionshell/bin")
}

/// Whether bs runs without its actions and their programs.
#[must_use]
pub fn bare() -> bool {
    crate::util::var("ACTIONS").is_ok_and(|v| v == "off")
}

/// Every action, and what could not be read of the files.
#[must_use]
pub fn load() -> (Store, Vec<String>) {
    // `BS_ACTIONS=off`: bs with nothing learned and nothing seeded, to
    // measure what a request costs before any action exists for it.
    if bare() {
        return (Store::default(), Vec::new());
    }
    let (mut store, mut problems) = Store::parse(SEED);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir())
        .map_or_else(|_| Vec::new(), |d| d.flatten().map(|e| e.path()).collect());
    files.retain(|p| {
        p.extension().is_some_and(|e| e == "act")
            // `BS_LEARN=off`: as if nothing had been learned yet.
            && (crate::learn::on() || p.file_name().is_none_or(|n| n != crate::learn::LEARNED))
    });
    // What was learned is read last: it stands in for what it repaired.
    files.sort_by_key(|p| {
        (
            p.file_name().is_some_and(|n| n == crate::learn::LEARNED),
            p.clone(),
        )
    });
    for file in files.into_iter().take(MAX_FILES) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let (more, bad) = Store::parse(&text);
        if file.file_name().is_some_and(|n| n == crate::learn::LEARNED) {
            store.teach(more);
        } else {
            store.merge(more);
        }
        problems.extend(bad.into_iter().map(|b| format!("{}: {b}", file.display())));
    }
    (store, problems)
}

/// The search path the steps run with: bs's own programs first.
#[must_use]
pub fn path() -> String {
    let rest = std::env::var("PATH").unwrap_or_default();
    if bare() {
        return rest;
    }
    format!("{}:{rest}", bin().display())
}

/// Whether a program of this name is among bs's own or on the PATH.
#[must_use]
pub fn has_program(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && path()
            .split(':')
            .filter(|d| !d.is_empty())
            .any(|d| Path::new(d).join(name).is_file())
}

/// Whether every program an action needs is there, and this folder is
/// inside the one it belongs to.
#[must_use]
pub fn usable(action: &Action, path: &str) -> bool {
    let here = action
        .place
        .as_ref()
        .is_none_or(|place| std::env::current_dir().is_ok_and(|cwd| cwd.starts_with(place)));
    here && action.need.iter().all(|program| {
        path.split(':')
            .filter(|d| !d.is_empty())
            .any(|d| Path::new(d).join(program).is_file())
    })
}

/// The variables a slot of an action gives for the words said, and
/// whether something stands behind the value: its kind (a colour, a
/// number), the action's own list of what there is, or its having worked
/// before. A value that worked before, said now with a slip or a word
/// more, is taken as it worked.
fn resolve_for(
    world: &dyn World,
    action: &Action,
    slot: (&str, &str),
    said: &str,
) -> Option<(Vec<(String, String)>, bool)> {
    let (name, kind) = slot;
    if let Some((_, line)) = action.lists.iter().find(|(slot, _)| slot == name) {
        let items = world.listed(&action.name, name, line);
        let (value, called) =
            crate::slots::pick_named(&items, said, |i| i.1.as_str()).or_else(|| {
                let near = crate::fuzzy::nearest(said, items.iter().map(|i| i.1.as_str()))?;
                items.iter().find(|i| i.1 == near)
            })?;
        return Some((
            vec![
                (name.to_owned(), value.clone()),
                (format!("{name}_name"), called.clone()),
            ],
            true,
        ));
    }
    if free(kind)
        && let Some(known) = world.vouched(&action.name, name, said)
    {
        return Some((vec![(name.to_owned(), known)], true));
    }
    resolve(world, name, kind, said).map(|vars| (vars, !free(kind)))
}

/// What of an action's telling words went unsaid in a loose fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsaid {
    /// Only small words were left out or put in.
    Nothing,
    /// Words after what was said: "play mr robot" for "play {title} on tv".
    Tail,
    /// A word before anything of the phrase was said: what is left is a
    /// few words in front of a slot, which fit almost anything.
    Head,
}

/// A loose fit with its slots resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    pub plan: Plan,
    /// What the fit cost (see [`crate::actions::Loose`]).
    pub cost: u32,
    /// What of the action's telling words went unsaid.
    pub unsaid: Unsaid,
    /// Whether every slot's value has something behind it.
    pub vouched: bool,
    /// Whether the action has worked here before.
    pub used: bool,
    /// The request as the action would have it said.
    pub shown: String,
}

/// The actions a request fits loosely (its spelling put right, words left
/// out or put in), each with its slots resolved, cheapest first.
#[must_use]
pub fn fits(store: &Store, world: &dyn World, request: &str, tag: Option<&str>) -> Vec<Fit> {
    let path = path();
    let asking = crate::actions::asks(request);
    store
        .loose(request, tag)
        .into_iter()
        .filter_map(|loose| {
            let action = store.actions.get(loose.action)?;
            if !usable(action, &path) || (asking && !action.answers()) {
                return None;
            }
            let mut vars = Vec::new();
            // Nothing vouches for a fit that has no value in it.
            let mut vouched = !loose.slots.is_empty();
            for (name, kind, said) in &loose.slots {
                let (more, backed) = resolve_for(world, action, (name, kind), said)?;
                vars.extend(more);
                vouched &= backed;
            }
            Some(Fit {
                plan: Plan {
                    action: action.clone(),
                    vars,
                },
                cost: loose.cost,
                unsaid: match (loose.missing, loose.headless) {
                    (false, _) => Unsaid::Nothing,
                    (true, false) => Unsaid::Tail,
                    (true, true) => Unsaid::Head,
                },
                vouched,
                used: world.used(&action.name),
                shown: loose.shown,
            })
        })
        .collect()
}

/// The actions a line names by a value alone: the whole line is what the
/// one slot of the action takes, and the action lists what there is for
/// it ("tokyo night", where the themes are listed). Only for a place whose
/// words are about one kind of thing already (the desktop's box, by its
/// tag) and that shows the plan before anything runs: at the prompt a
/// name alone is not a request.
#[must_use]
pub fn named(store: &Store, world: &dyn World, request: &str, tag: &str) -> Vec<Plan> {
    let path = path();
    store
        .actions
        .iter()
        .filter(|action| action.tags.iter().any(|t| t == tag) && usable(action, &path))
        .filter_map(|action| {
            let mut slots = action
                .phrases
                .iter()
                .flat_map(|p| p.pieces.iter())
                .filter_map(|piece| match piece {
                    crate::actions::Piece::Slot(name, kind) => Some((name.as_str(), kind.as_str())),
                    crate::actions::Piece::Word(_) => None,
                });
            let slot = slots.next()?;
            if slots.any(|other| other.0 != slot.0) || !action.lists.iter().any(|l| l.0 == slot.0) {
                return None;
            }
            let (vars, _) = resolve_for(world, action, slot, request)?;
            Some(Plan {
                action: action.clone(),
                vars,
            })
        })
        .collect()
}

/// The one loose fit that needs no second opinion. It is the cheapest by
/// itself, and one of these holds: every telling word of the action was
/// said (only small words were left out or put in, and spellings put
/// right); every value in it has something behind it; or nothing else
/// fits at all, the action has worked here before and the phrase kept its
/// head ("play mr robot", where things have been played on the TV; not
/// "write a haiku about my tv", which only ends like the phrase).
fn settled(fits: &[Fit]) -> Option<&Fit> {
    let first = fits.first()?;
    let alone = fits.get(1).is_none_or(|next| next.cost > first.cost);
    let only = fits.len() == 1 && first.used && first.unsaid != Unsaid::Head;
    (alone && (first.unsaid == Unsaid::Nothing || first.vouched || only)).then_some(first)
}

/// Whether the action [`find`] is sure of for a request is a guess at
/// words that left some of its own out ("play mr robot" for the TV), not
/// the action said: when a guess fails, the words were perhaps for
/// something else.
#[must_use]
pub fn guessed(store: &Store, world: &dyn World, request: &str, tag: Option<&str>) -> bool {
    let path = path();
    let said = store.lineups(request, tag).into_iter().any(|lineup| {
        store.actions.get(lineup.action).is_some_and(|action| {
            usable(action, &path)
                && lineup.slots.iter().all(|(name, kind, said)| {
                    resolve_for(world, action, (name, kind), said).is_some()
                })
        })
    });
    !said
        && settled(&fits(store, world, request, tag))
            .is_some_and(|fit| fit.unsaid != Unsaid::Nothing)
}

/// The action a request means. With `tag`, only actions carrying it.
#[must_use]
pub fn find(store: &Store, world: &dyn World, request: &str, tag: Option<&str>) -> Found {
    let path = path();
    for lineup in store.lineups(request, tag) {
        let Some(action) = store.actions.get(lineup.action) else {
            continue;
        };
        if !usable(action, &path) {
            continue;
        }
        let mut vars = Vec::new();
        let all = lineup.slots.iter().all(|(name, kind, said)| {
            resolve_for(world, action, (name, kind), said).is_some_and(|(v, _)| {
                vars.extend(v);
                true
            })
        });
        if all {
            return Found::Sure(Plan {
                action: action.clone(),
                vars,
            });
        }
    }
    // One pick is one action: "this and that" is more than a pick can do.
    if crate::actions::joins(request) {
        return Found::Nothing;
    }
    // Said with a slip, or with words left out or put in, and nothing
    // else it could be: it is that action.
    let fits = fits(store, world, request, tag);
    if let Some(fit) = settled(&fits) {
        return Found::Sure(fit.plan.clone());
    }
    // A question is answered, never acted on: "is the tv on" must not reach
    // "turn on my tv", whatever the model would say.
    let asking = crate::actions::asks(request);
    // The near ones are offered as they were given: a way of saying one
    // that was learned is found by its own words, and changes no prompt.
    let given = store.given();
    let fitting = fits
        .iter()
        .filter_map(|f| store.find(&f.plan.action.name).map(|(i, _)| i));
    let scored = store
        .nearest(request, tag, MAX_NEAR.saturating_mul(2))
        .into_iter()
        .filter(|(_, score)| *score >= NEAR_FLOOR)
        .map(|(i, _)| i);
    let mut seen: Vec<usize> = Vec::new();
    for i in fitting.chain(scored) {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    let near: Vec<Action> = seen
        .into_iter()
        .filter_map(|i| given.actions.get(i))
        .filter(|a| usable(a, &path) && (!asking || a.answers()))
        .take(MAX_NEAR)
        .cloned()
        .collect();
    if near.is_empty() {
        Found::Nothing
    } else {
        Found::Near(near)
    }
}

/// The plan for an action the model picked: its slots filled from whatever
/// words of the request are of each slot's kind. `None` when a slot stays
/// empty (the request then goes to the agent).
#[must_use]
pub fn fill(world: &dyn World, action: &Action, request: &str) -> Option<Plan> {
    let words: Vec<&str> = request.split_whitespace().collect();
    action.phrases.iter().find_map(|phrase| {
        let mut vars = Vec::new();
        for piece in &phrase.pieces {
            let crate::actions::Piece::Slot(name, kind) = piece else {
                continue;
            };
            // A slot that takes any words cannot be found by its kind.
            if free(kind) {
                return None;
            }
            vars.extend(spans(&words).find_map(|span| resolve(world, name, kind, &span))?);
        }
        Some(Plan {
            action: action.clone(),
            vars,
        })
    })
}

/// Whether a kind takes any words at all.
#[must_use]
pub fn free(kind: &str) -> bool {
    !kind.contains('|')
        && !matches!(
            kind,
            "color"
                | "colour"
                | "percent"
                | "number"
                | "onoff"
                | "profile"
                | "post"
                | "keys"
                | "site"
                | "app"
                | "bluetooth"
        )
}

/// Every run of one to four words of a request, longest first.
fn spans<'a>(words: &'a [&'a str]) -> impl Iterator<Item = String> + 'a {
    (1..=words.len().min(4)).rev().flat_map(move |len| {
        words
            .windows(len)
            .map(|w| w.join(" "))
            .collect::<Vec<_>>()
            .into_iter()
    })
}

/// Who calls MCP tools for an action: the text a tool answered, or why it
/// could not be called.
pub trait Tools {
    /// The host decides where to show an answer or diagnostic.
    fn display(&mut self, _failed: bool, _text: &str) {}

    /// # Errors
    /// With the reason, when the server or the tool fails.
    fn call(&mut self, server: &str, tool: &str, args: &Value) -> Result<String, String>;
}

/// The arguments of a tool call with the slots put in. A string that is
/// `#name` becomes the slot's value as JSON; `$name` inside a string
/// becomes its words. A name that is no slot is left as written.
#[must_use]
pub fn arguments(template: &Value, vars: &[(String, String)]) -> Value {
    let var = |name: &str| {
        vars.iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    match template {
        Value::String(text) => {
            if let Some(raw) = text.strip_prefix('#').and_then(var) {
                return serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.into()));
            }
            // Longest names first, so `$color_rgb` is not taken for `$color`.
            let mut names: Vec<&(String, String)> = vars.iter().collect();
            names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
            let mut out = text.clone();
            for (name, value) in names {
                out = out.replace(&format!("${name}"), value);
            }
            Value::String(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(|i| arguments(i, vars)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), arguments(v, vars)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Runs a plan: each step in order, stopping at the first that fails, then
/// the check when `check` is set.
///
/// # Errors
/// When bash cannot be started.
pub fn run(plan: &Plan, tools: &mut dyn Tools, check: bool) -> std::io::Result<Ran> {
    // The plan as it grows: a `set` step adds a variable for the rest.
    let mut plan = plan.clone();
    let steps = plan.action.steps.clone();
    for (at, step) in steps.iter().enumerate() {
        let started = Instant::now();
        let code = match step {
            Step::Run(line) => {
                let code = step_status(&plan, line, false)?;
                crate::trace::note("step", line, started, json!({"code": code}));
                code
            }
            Step::Call {
                server,
                tool,
                args,
                print,
            } => call_status(&plan, tools, (server, tool, args), *print),
            Step::Set { name, line } => {
                let (code, said) = step_output(&plan, line)?;
                crate::trace::note(
                    "set",
                    &format!("{name} = {}", crate::util::head(&said, 60)),
                    started,
                    json!({"code": code, "saw": line, "said": said}),
                );
                plan.vars.retain(|(n, _)| n != name);
                plan.vars.push((name.clone(), said));
                code
            }
        };
        if code != 0 {
            return Ok(Ran {
                code,
                failed: Some(at),
                checked: None,
                vars: plan.vars,
            });
        }
    }
    let checked = if check && !plan.action.check.is_empty() {
        let started = Instant::now();
        let held = holds(&plan)?;
        crate::trace::note(
            "check",
            if held { "held" } else { "did not hold" },
            started,
            json!({"ok": held, "saw": plan.action.check.join("\n")}),
        );
        Some(held)
    } else {
        None
    };
    Ok(Ran {
        code: 0,
        failed: None,
        checked,
        vars: plan.vars,
    })
}

/// Tools for the fixtures: nothing is called, and a call works unless its
/// server is the one named `fails`.
struct Stand;

impl Tools for Stand {
    fn call(&mut self, server: &str, _tool: &str, _args: &Value) -> Result<String, String> {
        if server == "fails" {
            Err("this server fails".to_owned())
        } else {
            Ok(String::new())
        }
    }
}

/// The one record in `text` as the store writes it, then `ran` and the
/// steps that were run, which it runs here (its shell lines for real, its
/// tool calls by a stand-in). `None` when the text is not one whole record.
/// This is what the brain's model of an action is compared with.
///
/// # Errors
/// When bash cannot be started.
pub fn replay(text: &str) -> std::io::Result<Option<String>> {
    let (store, problems) = Store::parse(text);
    let [action] = store.actions.as_slice() else {
        return Ok(None);
    };
    if !problems.is_empty() {
        return Ok(None);
    }
    let plan = Plan {
        action: action.clone(),
        vars: Vec::new(),
    };
    let ran = run(&plan, &mut Stand, false)?;
    let done = ran
        .failed
        .map_or(action.steps.len(), |at| at.saturating_add(1));
    let mut said = store.save().trim_end().to_owned();
    said.push_str("\nran\n");
    for step in action.steps.iter().take(done) {
        said.push_str("  ");
        said.push_str(&step.line());
        said.push('\n');
    }
    Ok(Some(said))
}

/// A plan with the variables its first `set` steps give, the ones before
/// anything is changed: what is there now, what it would become. They only
/// look, so a plan can be shown whole before it is run. `None` when one of
/// them fails: the request is not one the action can serve.
///
/// # Errors
/// When bash cannot be started.
pub fn prepared(plan: &Plan) -> std::io::Result<Option<Plan>> {
    let mut plan = plan.clone();
    let steps = plan.action.steps.clone();
    for step in &steps {
        let Step::Set { name, line } = step else {
            break;
        };
        let mut cmd = Command::new("bash");
        cmd.arg("-c").arg(line).env("PATH", path());
        for (var, value) in &plan.vars {
            cmd.env(var, value);
        }
        let out = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output()?;
        if !out.status.success() {
            return Ok(None);
        }
        let said = String::from_utf8_lossy(&out.stdout).trim_end().to_owned();
        plan.vars.retain(|(n, _)| n != name);
        plan.vars.push((name.clone(), said));
    }
    Ok(Some(plan))
}

/// Runs shell lines with variables, stopping at the first that fails: an
/// action's `undo`. The status of the last line run.
///
/// # Errors
/// When bash cannot be started.
pub fn run_lines(vars: &[(String, String)], lines: &[String]) -> std::io::Result<i32> {
    let plan = Plan {
        action: Action::default(),
        vars: vars.to_vec(),
    };
    for line in lines {
        let code = step_status(&plan, line, false)?;
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}

/// Whether the action's effect is there, waiting a little for slow things.
///
/// # Errors
/// When bash cannot be started.
pub fn holds(plan: &Plan) -> std::io::Result<bool> {
    let until = Instant::now()
        .checked_add(CHECK_FOR)
        .unwrap_or_else(Instant::now);
    loop {
        let mut all = true;
        for step in &plan.action.check {
            all = all && step_status(plan, step, true)? == 0;
        }
        if all || Instant::now() >= until {
            return Ok(all);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// One tool call: 0 when the tool answered without an error.
fn call_status(
    plan: &Plan,
    tools: &mut dyn Tools,
    (server, tool, args): (&str, &str, &str),
    print: bool,
) -> i32 {
    let template: Value = serde_json::from_str(args).unwrap_or(Value::Null);
    let sent = arguments(&template, &plan.vars);
    let started = Instant::now();
    let answer = tools.call(server, tool, &sent);
    crate::trace::note(
        "mcp",
        &format!("{server} {tool}"),
        started,
        json!({"saw": sent.to_string(), "said": answer.clone().unwrap_or_else(|why| why),
            "ok": answer.as_ref().is_ok_and(|a| !a.starts_with("tool error:"))}),
    );
    let failed = answer
        .as_ref()
        .map_or(true, |a| a.starts_with("tool error:"));
    let text = answer.unwrap_or_else(|why| why);
    // What went wrong is always said; an answer only when asked for.
    if failed {
        tools.display(true, &format!("{server} {tool}: {text}"));
    } else if print {
        tools.display(false, &text);
    }
    i32::from(failed)
}

fn step_status(plan: &Plan, step: &str, quiet: bool) -> std::io::Result<i32> {
    let mut cmd = Command::new("bash");
    cmd.arg("-c").arg(step).env("PATH", path());
    for (name, value) in &plan.vars {
        cmd.env(name, value);
    }
    if quiet {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    Ok(cmd.status()?.code().unwrap_or(1))
}

/// A shell line's status and what it printed, without the last line break.
fn step_output(plan: &Plan, step: &str) -> std::io::Result<(i32, String)> {
    let mut cmd = Command::new("bash");
    cmd.arg("-c").arg(step).env("PATH", path());
    for (name, value) in &plan.vars {
        cmd.env(name, value);
    }
    let out = cmd.stdin(Stdio::null()).stderr(Stdio::inherit()).output()?;
    let said = String::from_utf8_lossy(&out.stdout).trim_end().to_owned();
    Ok((out.status.code().unwrap_or(1), said))
}

/// A plan as one line: the action's name, then each variable.
#[must_use]
pub fn line(plan: &Plan) -> String {
    let mut s = plan.action.name.clone();
    for (name, value) in &plan.vars {
        let _ = write!(s, "\t{name}={value}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slots::tests::Fake;

    const TEXT: &str = "\
lights-color
  say turn [all] [my] lights {color} | lights {color}
  run true

open-app
  say open {app}
  run true

open-site
  say open {site} in [my] browser | open {site}
  run true

watch
  say put {title} on [my] tv
  run true

gone
  say frobnicate
  need no-such-program-anywhere
  run true
";

    fn found(request: &str) -> Found {
        let (store, problems) = Store::parse(TEXT);
        assert_eq!(problems, Vec::<String>::new());
        find(&store, &Fake, request, None)
    }

    fn sure(request: &str) -> Option<String> {
        match found(request) {
            Found::Sure(plan) => Some(line(&plan)),
            _ => None,
        }
    }

    #[test]
    fn a_sure_match_has_every_slot_resolved() {
        assert_eq!(
            sure("Turn all my lights red"),
            Some("lights-color\tcolor=red\tcolor_rgb=[255,0,0]\tcolor_hex=ff0000".into())
        );
        assert_eq!(
            sure("open Trees of doom"),
            Some("open-app\tapp=trees\tapp_name=Trees of Doom".into())
        );
    }

    #[test]
    fn the_next_lineup_is_tried_when_a_slot_does_not_resolve() {
        // No app is called google; the site is.
        assert_eq!(
            sure("open google"),
            Some("open-site\tsite=https://www.google.com".into())
        );
        assert_eq!(
            sure("open google in my browser"),
            Some("open-site\tsite=https://www.google.com".into())
        );
    }

    #[test]
    fn close_but_not_sure_is_offered_for_a_pick() {
        let near = match found("make the lights look red") {
            Found::Near(actions) => actions,
            _ => Vec::new(),
        };
        assert_eq!(near.first().map(|a| a.name.as_str()), Some("lights-color"));
        assert_eq!(found("write a poem about the sea"), Found::Nothing);
    }

    #[test]
    fn an_action_whose_program_is_missing_does_not_exist() {
        assert_eq!(found("frobnicate"), Found::Nothing);
    }

    #[test]
    fn a_picked_action_fills_its_slots_from_the_request() {
        let (store, _) = Store::parse(TEXT);
        let lights = store.find("lights-color").map(|(_, a)| a.clone());
        let plan = lights.and_then(|a| fill(&Fake, &a, "make the lights look red"));
        assert_eq!(
            plan.map(|p| line(&p)),
            Some("lights-color\tcolor=red\tcolor_rgb=[255,0,0]\tcolor_hex=ff0000".into())
        );
        // A title can be any words: it cannot be told from the rest.
        let watch = store.find("watch").map(|(_, a)| a.clone());
        assert_eq!(
            watch.and_then(|a| fill(&Fake, &a, "silicon valley please")),
            None
        );
    }

    #[test]
    fn steps_see_the_slots_as_variables_and_stop_at_a_failure() {
        let (store, _) = Store::parse(
            "t\n  say x\n  run [ \"$v\" = \"it's; rm -rf /\" ]\n  run exit 3\n  run exit 9\n",
        );
        let plan = Plan {
            action: store.actions.first().cloned().unwrap_or_default(),
            vars: vec![("v".into(), "it's; rm -rf /".into())],
        };
        assert_eq!(
            run(&plan, &mut Recorder::default(), false)
                .ok()
                .map(|r| r.code),
            Some(3)
        );
    }

    #[test]
    fn a_record_is_written_back_in_the_store_order_and_run_to_its_first_failure() {
        let text = "t\n  check true\n  run true\n  say x\n  call fails set {}\n  run true\n";
        let want = "t\n  say x\n  run true\n  call fails set {}\n  run true\n  check true\n\
                    ran\n  run true\n  call fails set {}\n";
        assert_eq!(super::replay(text).ok().flatten().as_deref(), Some(want));
        assert_eq!(super::replay("t\n  runs true\n").ok().flatten(), None);
        assert_eq!(
            super::replay("a\n  say x\nb\n  say y\n").ok().flatten(),
            None
        );
    }

    /// Tools that only write down what they were asked.
    #[derive(Default)]
    struct Recorder(Vec<String>);

    impl Tools for Recorder {
        fn call(&mut self, server: &str, tool: &str, args: &Value) -> Result<String, String> {
            self.0.push(format!("{server} {tool} {args}"));
            if tool == "broken" {
                Err("it is broken".into())
            } else {
                Ok("done".into())
            }
        }
    }

    #[test]
    fn a_tool_call_gets_the_slots_as_json() {
        let (store, problems) = Store::parse(
            "l\n  say lights {color} for {who:text}\n  call home set \
             {\"rgb\":\"#color_rgb\",\"name\":\"$color\",\"note\":\"for $who\",\"on\":true}\n  \
             call home broken {}\n  call home never {}\n",
        );
        assert_eq!(problems, Vec::<String>::new());
        let plan = match find(&store, &Fake, "lights red for \"Bo\"", None) {
            Found::Sure(plan) => plan,
            _ => Plan {
                action: Action::default(),
                vars: Vec::new(),
            },
        };
        let mut tools = Recorder::default();
        assert_eq!(run(&plan, &mut tools, false).ok().map(|r| r.code), Some(1));
        assert_eq!(
            tools.0,
            [
                r#"home set {"name":"red","note":"for Bo","on":true,"rgb":[255,0,0]}"#,
                "home broken {}",
            ]
        );
    }
    /// A home with two lights, where Silicon Valley has been played.
    struct Home;

    impl World for Home {
        fn apps(&self) -> Vec<crate::slots::App> {
            Vec::new()
        }
        fn bluetooth(&self) -> Vec<(String, String)> {
            Vec::new()
        }
        fn listed(&self, _action: &str, _slot: &str, _line: &str) -> Vec<(String, String)> {
            vec![
                ("AA".into(), "Cync light".into()),
                ("BB".into(), "LED strip".into()),
            ]
        }
        fn vouched(&self, action: &str, slot: &str, said: &str) -> Option<String> {
            (action == "tv-play" && slot == "title")
                .then(|| crate::fuzzy::nearest(said, ["Silicon Valley"].into_iter()))
                .flatten()
                .map(str::to_owned)
        }
        fn used(&self, action: &str) -> bool {
            action == "tv-play"
        }
    }

    const HOME: &str = "\
tv-play
  say (put|play|watch) {title} on [my|the] tv [using plex|with plex]
  run true

tv-off
  say turn off [my|the] tv | turn [my|the] tv off
  run true

tv-louder
  say [my|the] tv louder | turn up [my|the] tv
  run true

install
  say install {package}
  run true

light-power
  say turn {state:onoff} [the|my] {light} [light|lamp] | turn [the|my] {light} [light|lamp] {state:onoff}
  list light true
  run true

light-color
  say (make|turn) [the|my] {light} [light|lamp] [to] {color}
  list light true
  run true
";

    fn at_home(world: &dyn World, request: &str) -> Option<String> {
        let (store, problems) = Store::parse(HOME);
        assert_eq!(problems, Vec::<String>::new());
        match find(&store, world, request, None) {
            Found::Sure(plan) => Some(line(&plan)),
            _ => None,
        }
    }

    #[test]
    fn a_title_said_with_its_service_goes_to_the_tv() {
        let (store, problems) = Store::parse(SEED);
        assert_eq!(problems, Vec::<String>::new());
        let sure = |request: &str| match find(&store, &Fake, request, None) {
            Found::Sure(plan) => Some(line(&plan)),
            _ => None,
        };
        let play = |title: &str| Some(format!("tv-play\ttitle={title}"));
        assert_eq!(sure("play silicon valley hbo"), play("silicon valley"));
        assert_eq!(
            sure("watch silicon valley on hbo max"),
            play("silicon valley")
        );
        assert_eq!(sure("put on the bear from hulu"), play("the bear"));
        assert_eq!(
            sure("play stranger things netflix"),
            play("stranger things")
        );
        assert_eq!(
            sure("put the sixth sense on my tv"),
            play("the sixth sense")
        );
        // A name that only ends like a service keeps its words.
        assert_ne!(sure("play mad max"), play("mad"));
    }

    #[test]
    fn a_slip_of_the_fingers_or_a_small_word_more_is_still_the_action() {
        let play = |title: &str| Some(format!("tv-play\ttitle={title}"));
        // The action's own words misspelled; the title stays as typed,
        // for the action to find.
        assert_eq!(at_home(&Fake, "paly seinfield on my tv"), play("seinfield"));
        assert_eq!(at_home(&Fake, "playy mr robot on my tv"), play("mr robot"));
        // Small words put in, and the action's own.
        assert_eq!(
            at_home(&Fake, "play the wire on my tv through plex"),
            play("the wire")
        );
        assert_eq!(
            at_home(&Fake, "turn the tv off for me"),
            Some("tv-off".into())
        );
        // A telling word that is not the action's is not passed over.
        assert_eq!(at_home(&Fake, "turn off my tv tomorrow"), None);
        assert_eq!(at_home(&Fake, "never turn off my tv"), None);
    }

    #[test]
    fn words_left_out_need_something_behind_them() {
        // No history: "on my tv" unsaid is a guess, and is not acted on.
        assert_eq!(at_home(&Fake, "play mr robot"), None);
        assert_eq!(at_home(&Fake, "louder"), None);
        // A slot alone is no fit: this is not "install {package}".
        let (store, _) = Store::parse(HOME);
        let fitting: Vec<String> = fits(&store, &Fake, "play mr robot", None)
            .into_iter()
            .map(|f| f.plan.action.name)
            .collect();
        assert_eq!(fitting, ["tv-play"]);
        // The title worked before: said short, misspelled, or with a word
        // more, it is that title.
        let known = Some("tv-play\ttitle=Silicon Valley".to_owned());
        assert_eq!(at_home(&Home, "play silicon valley"), known);
        assert_eq!(at_home(&Home, "paly sillycon valey"), known);
        assert_eq!(at_home(&Home, "play silicon valley hbo on my tv"), known);
        // Things have been played before, and nothing else fits.
        assert_eq!(
            at_home(&Home, "play mr robot"),
            Some("tv-play\ttitle=mr robot".into())
        );
        // An action with no value in it is never vouched for.
        assert_eq!(at_home(&Home, "louder"), None);
        // A sentence that only ends like the phrase is not that action,
        // however often things were played: the phrase lost its head, and
        // the words in front of "tv" are no title.
        assert_eq!(at_home(&Home, "write a haiku about my tv"), None);
        assert_eq!(at_home(&Home, "explain how to turn off a tv"), None);
        assert_eq!(at_home(&Home, "sure turn off my tv"), None);
    }

    #[test]
    fn a_listed_slot_takes_what_names_one_thing() {
        assert_eq!(
            at_home(&Home, "turn off the strip"),
            Some("light-power\tstate=off\tlight=BB\tlight_name=LED strip".into())
        );
        assert_eq!(
            at_home(&Home, "turn the cync lamp on"),
            Some("light-power\tlight=AA\tlight_name=Cync light\tstate=on".into())
        );
        assert_eq!(
            at_home(&Home, "make the led stirp blue"),
            Some(
                "light-color\tlight=BB\tlight_name=LED strip\tcolor=blue\t\
                 color_rgb=[0,0,255]\tcolor_hex=0000ff"
                    .into()
            )
        );
        // No light is called that.
        assert_eq!(at_home(&Home, "turn off the oven"), None);
    }
}

//! The plan: what a request would do, said before it is done, and taken
//! back after. A plan is an action with its slots filled; this is how it
//! is shown (a title a person reads, and the command it comes to), and the
//! record of what was done that `undo` reverses.

use crate::act::Plan;
use crate::actions::{Phrase, Piece, Step};
use crate::util::xdg;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The most things done that can still be taken back.
const MAX_KEPT: usize = 50;

/// A plan as a person is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// What it does: "Set the theme to Tokyo Night".
    pub title: String,
    /// The command it comes to: `omarchy theme set "Tokyo Night"`.
    pub command: String,
    /// Whether it can be taken back.
    pub undo: bool,
}

/// `text` with every `$name` and `${name}` of the variables put in, the
/// longest names first (`$theme_name` before `$theme`).
#[must_use]
pub fn filled(text: &str, vars: &[(String, String)]) -> String {
    let mut vars: Vec<&(String, String)> = vars.iter().collect();
    vars.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut out = text.to_owned();
    for (name, value) in vars {
        out = out.replace(&format!("${{{name}}}"), value);
        out = out.replace(&format!("${name}"), value);
    }
    out
}

/// An action with no title of its own, as it is asked for: its fullest way
/// of being said, with the values in it, a capital first.
fn said(plan: &Plan) -> String {
    let value = |name: &str| {
        let called = format!("{name}_name");
        let of = |want: &str| {
            plan.vars
                .iter()
                .find(|(n, _)| n == want)
                .map(|(_, v)| v.as_str())
        };
        of(&called).or_else(|| of(name)).unwrap_or(name).to_owned()
    };
    // The first of the fullest: the wording its author put first.
    let fullest = plan
        .action
        .phrases
        .iter()
        .fold(None, |best: Option<&Phrase>, p| match best {
            Some(b) if b.pieces.len() >= p.pieces.len() => Some(b),
            _ => Some(p),
        });
    let words: Vec<String> = fullest.map_or_else(
        || vec![plan.action.name.clone()],
        |phrase| {
            phrase
                .pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Word(word) => word.clone(),
                    Piece::Slot(name, _) => value(name),
                })
                .collect()
        },
    );
    let line = words.join(" ");
    let mut letters = line.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// How a plan is shown: the action's own title and command where it gives
/// them, else its first way of being said and its last step.
#[must_use]
pub fn shown(plan: &Plan) -> Shown {
    let action = &plan.action;
    let title = action
        .title
        .as_ref()
        .map_or_else(|| said(plan), |title| filled(title, &plan.vars));
    let last = action.steps.iter().rev().find_map(|step| match step {
        Step::Run(line) => Some(line.clone()),
        Step::Call {
            server, tool, args, ..
        } => Some(format!("{server} {tool} {args}")),
        Step::Set { .. } => None,
    });
    let command = action
        .show
        .clone()
        .or(last)
        .map_or_else(String::new, |line| filled(&line, &plan.vars));
    Shown {
        title,
        command,
        undo: !action.undo.is_empty(),
    }
}

/// A plan as JSON, for a front end that is not this program.
#[must_use]
pub fn json_of(plan: &Plan) -> Value {
    let shown = shown(plan);
    json!({"ok": true, "action": plan.action.name, "title": shown.title,
        "command": shown.command, "undo": shown.undo, "effects":crate::batch::describe(plan)})
}

/// Something done that can be taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub title: String,
    /// The lines that take it back.
    pub undo: Vec<String>,
    /// The variables as the steps left them.
    pub vars: Vec<(String, String)>,
}

fn file() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("actionshell/undo.jsonl")
}

fn line_of(done: &Done) -> String {
    json!({"title": done.title, "undo": done.undo, "vars": done.vars}).to_string()
}

fn read(line: &str) -> Option<Done> {
    let v: Value = serde_json::from_str(line).ok()?;
    let texts = |key: &str| -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect()
    };
    let vars = v
        .get("vars")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let name = pair.get(0)?.as_str()?;
            let value = pair.get(1)?.as_str()?;
            Some((name.to_owned(), value.to_owned()))
        })
        .collect();
    Some(Done {
        title: v.get("title")?.as_str()?.to_owned(),
        undo: texts("undo"),
        vars,
    })
}

/// Keeps what was done, when it can be taken back.
pub fn keep(plan: &Plan, vars: &[(String, String)]) {
    if plan.action.undo.is_empty() || cfg!(test) {
        return;
    }
    let done = Done {
        title: shown(plan).title,
        undo: plan.action.undo.clone(),
        vars: vars.to_vec(),
    };
    let path = file();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<&str> = text.lines().collect();
    let new = line_of(&done);
    lines.push(&new);
    let from = lines.len().saturating_sub(MAX_KEPT);
    let kept: Vec<&str> = lines.into_iter().skip(from).collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, kept.join("\n") + "\n");
}

/// The last thing done that can be taken back, left on the record.
#[must_use]
pub fn last() -> Option<Done> {
    let text = std::fs::read_to_string(file()).ok()?;
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(read)
}

/// The last thing done that can be taken back, taken off the record.
#[must_use]
pub fn take_last() -> Option<Done> {
    let path = file();
    let text = std::fs::read_to_string(&path).ok()?;
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let last = read(lines.pop()?)?;
    let rest = if lines.is_empty() {
        String::new()
    } else {
        lines.join("\n") + "\n"
    };
    let _ = std::fs::write(path, rest);
    Some(last)
}

/// Takes back the last thing done: its title, or why nothing was.
///
/// # Errors
/// As a line a person can read: nothing to take back, or the lines that
/// take it back failed.
pub fn undo() -> Result<String, String> {
    let done = take_last().ok_or_else(|| "nothing to undo".to_owned())?;
    match crate::act::run_lines(&done.vars, &done.undo) {
        Ok(0) => Ok(done.title),
        Ok(code) => Err(format!(
            "could not reverse \"{}\" (exit status {code})",
            done.title
        )),
        Err(e) => Err(format!("could not reverse \"{}\": {e}", done.title)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Store;

    fn plan(text: &str, vars: &[(&str, &str)]) -> Plan {
        let (store, problems) = Store::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        Plan {
            action: store.actions.first().cloned().unwrap_or_default(),
            vars: vars
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn a_plan_is_shown_as_a_title_and_the_command_it_comes_to() {
        let theme = plan(
            "theme\n  say set [the] theme to {theme}\n  title Set the theme to $theme\n  \
             set was omarchy theme current\n  run omarchy theme set \"$theme\"\n  \
             undo omarchy theme set \"$was\"\n",
            &[("theme", "Tokyo Night")],
        );
        assert_eq!(
            shown(&theme),
            Shown {
                title: "Set the theme to Tokyo Night".into(),
                command: "omarchy theme set \"Tokyo Night\"".into(),
                undo: true,
            }
        );
        // A command of its own to show, and no way back.
        let speed = plan(
            "speed\n  say faster by {percent}\n  title Pointer speed: $was to $to\n  \
             show hl.config({ input = { sensitivity = $to } })\n  run desk speed set \"$to\"\n",
            &[("percent", "50"), ("was", "0"), ("to", "0.5")],
        );
        assert_eq!(
            shown(&speed),
            Shown {
                title: "Pointer speed: 0 to 0.5".into(),
                command: "hl.config({ input = { sensitivity = 0.5 } })".into(),
                undo: false,
            }
        );
        // No title given: the way it is said, with its slots put in and
        // a capital first.
        let plain = plan(
            "p\n  say play {title} on tv\n  run tv play \"$title\"\n",
            &[("title", "Dune")],
        );
        assert_eq!(shown(&plain).title, "Play Dune on tv");
    }

    #[test]
    fn longer_names_are_put_in_first() {
        let vars = vec![
            ("light".to_owned(), "AA".to_owned()),
            ("light_name".to_owned(), "LED strip".to_owned()),
        ];
        assert_eq!(
            filled("Turn the $light_name off ($light, ${light})", &vars),
            "Turn the LED strip off (AA, AA)"
        );
    }

    #[test]
    fn what_was_done_is_read_back_as_it_was_kept() {
        let done = Done {
            title: "Move the bar to the bottom".into(),
            undo: vec!["omarchy bar position $was".into()],
            vars: vec![
                ("side".into(), "bottom".into()),
                ("was".into(), "top".into()),
            ],
        };
        assert_eq!(read(&line_of(&done)), Some(done));
        assert_eq!(read("not json"), None);
    }
}

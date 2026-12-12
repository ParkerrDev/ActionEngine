//! Actions: what bs can do without thinking.
//!
//! An action is a name, the ways a person asks for it, and the steps that do
//! it. The store is text, one record an action:
//!
//! ```text
//! tv-volume
//!   say (turn|set) [my] tv volume to {percent} | tv volume {percent}
//!   tag tv openair
//!   need tv
//!   run tv volume "$percent"
//!   check [ "$(tv volume)" = "$percent" ]
//! ```
//!
//! `say` holds phrases: `(a|b)` is a choice, `[x]` may be left out, `{name}`
//! is a slot (`{name:kind}` when the kind is not the name). `need` names the
//! programs the steps use: on a machine without them the action does not
//! exist. A request that
//! lines up with a phrase, every slot resolved, is a sure match and runs
//! with no model call.
//!
//! The steps run in order and the first that fails ends the action:
//!
//! - `run LINE` is a shell line. Slot values reach it as environment
//!   variables (`$percent`), never as text pasted into the line, so nothing
//!   a person says is ever parsed as code.
//! - `call SERVER TOOL JSON` calls a tool of an MCP server; `read` does the
//!   same and prints what the tool answered. In the JSON, a string that is
//!   `"$name"` (or holds `$name`) gets the slot's words, and `"#name"`
//!   becomes the slot's value as JSON itself: a number, or a list such as a
//!   colour's `[255,0,0]`.

use std::collections::HashMap;
use std::fmt::Write as _;

/// The most phrases one `say` line may spell out.
const MAX_PHRASES: usize = 256;
/// The most words a slot may take from a request.
const MAX_SPAN: usize = 12;
/// The most matcher steps for one phrase against one request.
const MAX_STEPS: u32 = 20_000;

/// One piece of a phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// A word that must be said (already folded by `fold`).
    Word(String),
    /// A slot: its name and its kind.
    Slot(String, String),
}

/// One way of asking for an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phrase {
    pub pieces: Vec<Piece>,
}

impl Phrase {
    /// How much it pins down: the more, the more specific the match. Every
    /// word that is not filler counts 16, and a filler word 1, so of two
    /// phrases alike but for a "my", the one that names it wins and the
    /// slot beside it does not swallow the word.
    #[must_use]
    pub fn weight(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| match p {
                Piece::Word(w) if filler(w) => 1,
                Piece::Word(_) => 16,
                Piece::Slot(..) => 0,
            })
            .sum()
    }

    /// The phrase as a person would read it.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = String::new();
        for p in &self.pieces {
            if !s.is_empty() {
                s.push(' ');
            }
            match p {
                Piece::Word(w) => s.push_str(w),
                Piece::Slot(name, _) => {
                    let _ = write!(s, "{{{name}}}");
                }
            }
        }
        s
    }
}

/// An action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    /// The `say` lines as written, for saving the record back.
    pub say: Vec<String>,
    pub phrases: Vec<Phrase>,
    pub tags: Vec<String>,
    /// Programs the steps need: without them the action is not offered.
    pub need: Vec<String>,
    /// What it does, in order; the first step that fails ends the action.
    pub steps: Vec<Step>,
    /// Shell lines that all succeed when the action had its effect.
    pub check: Vec<String>,
    /// How the answer is given: `say` to speak what the steps print.
    pub tell: Option<String>,
    /// The folder it belongs to (`in`): it is offered there and below, and
    /// nowhere else. What is learned inside a project is that project's.
    pub place: Option<String>,
    /// Slots whose values a command lists (`list SLOT LINE`): the line
    /// prints a value a line, or a value, a tab and its name. What is said
    /// for the slot is taken for the one it names, slips and all.
    pub lists: Vec<(String, String)>,
    /// What a slot's value is properly called, asked once it worked
    /// (`called SLOT LINE`): what was typed for a title may have had a
    /// slip in it, and it is the title found that is remembered.
    pub called: Vec<(String, String)>,
    /// What it does, for a person to read before it runs (`title`), with
    /// slots as in the steps: `Set the theme to $theme_name`.
    pub title: Option<String>,
    /// The command it comes to, for a person to read before it runs
    /// (`show`), with slots as in the steps. Without one, its last step.
    pub show: Option<String>,
    /// Shell lines that take it back (`undo`). A `set` step before the
    /// change keeps what was there: "omarchy theme set \"$was\"".
    pub undo: Vec<String>,
}

impl Action {
    /// Whether the action answers a question: one of its phrases asks one
    /// ("what is the weather like this week").
    #[must_use]
    pub fn answers(&self) -> bool {
        self.phrases.iter().any(|phrase| {
            phrase
                .pieces
                .iter()
                .find_map(|piece| match piece {
                    Piece::Word(word) if !filler(word) => Some(question(word)),
                    Piece::Word(_) => None,
                    Piece::Slot(..) => Some(false),
                })
                .unwrap_or(false)
        })
    }
}

/// One step of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A shell line.
    Run(String),
    /// A tool of an MCP server, its arguments as a JSON template, and
    /// whether what the tool answers is printed.
    Call {
        server: String,
        tool: String,
        args: String,
        print: bool,
    },
    /// A shell line whose output becomes a variable of the steps after it:
    /// what is there now (which lights, which window) put into a later
    /// shell line or tool call.
    Set { name: String, line: String },
}

impl Step {
    /// The step as a record has it: its key, then what it does.
    #[must_use]
    pub fn line(&self) -> String {
        match self {
            Self::Run(line) => format!("run {line}"),
            Self::Set { name, line } => format!("set {name} {line}"),
            Self::Call {
                server,
                tool,
                args,
                print,
            } => {
                let verb = if *print { "read" } else { "call" };
                format!("{verb} {server} {tool} {args}")
            }
        }
    }
}

/// Every action there is.
#[derive(Debug, Default)]
pub struct Store {
    pub actions: Vec<Action>,
    /// Once something learned was added ([`Store::teach`]): for each action
    /// that was there before, how many of its `say` lines and phrases were.
    own: Option<Vec<(usize, usize)>>,
}

/// A request lined up with a phrase: which action, and the words each slot
/// took (as the person wrote them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineup {
    pub action: usize,
    pub weight: usize,
    pub slots: Vec<(String, String, String)>,
}

/// A request lined up with a phrase when words may be left out of it or
/// said in between: "play silicon valley" for "play {title} on tv".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loose {
    pub action: usize,
    /// What the fit cost: 0 when only spellings were put right, 1 for a
    /// small word left out or put in, 2 for a telling word left out.
    pub cost: u32,
    /// Whether a telling word of the phrase went unsaid: such a fit is a
    /// guess at what was meant, where one without is only said untidily.
    pub missing: bool,
    /// Whether the phrase lost its head: a telling word went unsaid before
    /// any of the phrase was said. What is left is a few words in front of
    /// a slot, which fit almost anything.
    pub headless: bool,
    pub slots: Vec<(String, String, String)>,
    /// The phrase said in full, with the slots as they were said.
    pub shown: String,
}

/// The most a loose fit may cost.
pub const MAX_LOOSE: u32 = 3;

/// A word of a request: as written, and folded for comparing.
#[derive(Debug, Clone)]
struct Said {
    raw: String,
    folded: String,
}

impl Store {
    /// A store of these actions.
    #[must_use]
    pub const fn of(actions: Vec<Action>) -> Self {
        Self { actions, own: None }
    }

    /// Reads a store's text. Lines it cannot place are reported, not fatal:
    /// one bad record must not take every action away.
    #[must_use]
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut actions: Vec<Action> = Vec::new();
        let mut problems = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let at = n.saturating_add(1);
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            if !line.starts_with([' ', '\t']) {
                actions.push(Action {
                    name: line.trim().to_owned(),
                    ..Action::default()
                });
                continue;
            }
            let Some(action) = actions.last_mut() else {
                problems.push(format!("line {at}: a field before any action"));
                continue;
            };
            let field = line.trim();
            let (key, value) = field.split_once(' ').unwrap_or((field, ""));
            if let Err(why) = set_field(action, key, value.trim()) {
                problems.push(format!("line {at} ({}): {why}", action.name));
            }
        }
        (Self::of(actions), problems)
    }

    /// Adds another store's actions; one of the same name replaces the
    /// old, and a record with no steps adds its ways of saying to the old.
    pub fn merge(&mut self, other: Self) {
        for a in other.actions {
            match self.actions.iter_mut().find(|x| x.name == a.name) {
                Some(slot) if a.steps.is_empty() => {
                    for say in a.say {
                        if !slot.say.contains(&say) {
                            slot.say.push(say);
                        }
                    }
                    for phrase in a.phrases {
                        if !slot.phrases.contains(&phrase) {
                            slot.phrases.push(phrase);
                        }
                    }
                }
                Some(slot) => *slot = a,
                None => self.actions.push(a),
            }
        }
    }

    /// Adds what was learned. It is found by its own words, and is never
    /// offered for other words: [`Store::nearest`] and [`Store::given`]
    /// leave it out, so that nothing learned enters a prompt unasked. An
    /// action that was repaired stands in for the old one everywhere.
    pub fn teach(&mut self, other: Self) {
        let mut own = self.own.take().unwrap_or_else(|| {
            self.actions
                .iter()
                .map(|a| (a.say.len(), a.phrases.len()))
                .collect()
        });
        for a in other.actions {
            let whole = !a.steps.is_empty();
            let count = (a.say.len(), a.phrases.len());
            let at = self.actions.iter().position(|x| x.name == a.name);
            self.merge(Self::of(vec![a]));
            if whole && let Some(slot) = at.and_then(|i| own.get_mut(i)) {
                *slot = count;
            }
        }
        self.own = Some(own);
    }

    /// The actions that were given, each with the ways of saying it that
    /// were given: all of them but what was learned.
    fn offered(&self) -> impl Iterator<Item = (usize, &Action, &[Phrase])> {
        let most = self.own.as_ref().map_or(self.actions.len(), Vec::len);
        self.actions.iter().enumerate().take(most).map(|(i, a)| {
            let kept = self
                .own
                .as_ref()
                .and_then(|own| own.get(i))
                .map_or(a.phrases.len(), |(_, phrases)| *phrases);
            (i, a, a.phrases.get(..kept).unwrap_or(&a.phrases))
        })
    }

    /// A store of what was given alone: what a prompt may be made from.
    /// Its actions are in the places they have in this store.
    #[must_use]
    pub fn given(&self) -> Self {
        let actions = self
            .offered()
            .map(|(i, a, phrases)| {
                let said = self
                    .own
                    .as_ref()
                    .and_then(|own| own.get(i))
                    .map_or(a.say.len(), |(say, _)| *say);
                Action {
                    say: a.say.get(..said).unwrap_or(&a.say).to_vec(),
                    phrases: phrases.to_vec(),
                    ..a.clone()
                }
            })
            .collect();
        Self::of(actions)
    }

    /// The action of this name.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<(usize, &Action)> {
        self.actions
            .iter()
            .enumerate()
            .find(|(_, a)| a.name == name)
    }

    /// Every way the request lines up with a phrase, most specific first.
    /// With `tag`, only actions carrying it are tried.
    #[must_use]
    pub fn lineups(&self, request: &str, tag: Option<&str>) -> Vec<Lineup> {
        let said = hear(request);
        let mut found: Vec<Lineup> = Vec::new();
        for (i, action) in self.actions.iter().enumerate() {
            if tag.is_some_and(|t| !action.tags.iter().any(|x| x == t)) {
                continue;
            }
            let best = action
                .phrases
                .iter()
                .filter_map(|p| {
                    line_up(&p.pieces, &said).map(|slots| Lineup {
                        action: i,
                        weight: p.weight(),
                        slots,
                    })
                })
                .max_by_key(|l| l.weight);
            found.extend(best);
        }
        found.sort_by(|a, b| b.weight.cmp(&a.weight).then(a.action.cmp(&b.action)));
        found
    }

    /// Every action a request fits when its spelling is put right and
    /// words may be left out or put in, cheapest fit first: one fit an
    /// action. A word said that the phrase does not have may be passed
    /// over when it is a small word or one of the action's own; a word of
    /// the phrase may go unsaid; at least one telling word or a slot has to
    /// be there. With `tag`, only actions carrying it.
    #[must_use]
    pub fn loose(&self, request: &str, tag: Option<&str>) -> Vec<Loose> {
        let mut known = self.vocabulary();
        known.extend(
            self.actions
                .iter()
                .flat_map(|a| a.tags.iter().map(String::as_str)),
        );
        let said = spelled(hear(request), &known);
        let mut found: Vec<Loose> = Vec::new();
        for (i, action) in self.actions.iter().enumerate() {
            if tag.is_some_and(|t| !action.tags.iter().any(|x| x == t)) {
                continue;
            }
            let mut own: Vec<&str> = action.tags.iter().map(String::as_str).collect();
            own.extend(action.phrases.iter().flat_map(|p| {
                p.pieces.iter().filter_map(|piece| match piece {
                    Piece::Word(w) => Some(w.as_str()),
                    Piece::Slot(..) => None,
                })
            }));
            let best = action
                .phrases
                .iter()
                .filter_map(|p| {
                    let wordy = p
                        .pieces
                        .iter()
                        .any(|piece| matches!(piece, Piece::Word(w) if !small(w)));
                    let mut search = Search {
                        own: &own,
                        wordy,
                        steps: 0,
                        best: None,
                    };
                    loose_walk(
                        &p.pieces,
                        &said,
                        Sofar::default(),
                        &mut Vec::new(),
                        &mut search,
                    );
                    search.best.map(|(so_far, slots)| Loose {
                        action: i,
                        cost: so_far.cost,
                        missing: so_far.missing,
                        headless: so_far.headless,
                        shown: shown(p, &slots),
                        slots,
                    })
                })
                .min_by_key(|l| l.cost);
            found.extend(best);
        }
        found.sort_by(|a, b| a.cost.cmp(&b.cost).then(a.action.cmp(&b.action)));
        found
    }

    /// The actions nearest a request that lined up with none, best first:
    /// each with a score from 0 to 1000. What was learned is not among
    /// them, and does not change how near the others are.
    #[must_use]
    pub fn nearest(&self, request: &str, tag: Option<&str>, most: usize) -> Vec<(usize, u32)> {
        let said: Vec<String> = hear(request)
            .into_iter()
            .map(|s| s.folded)
            .filter(|w| !filler(w))
            .collect();
        let rarity = self.rarity();
        let mut scored: Vec<(usize, u32)> = self
            .offered()
            .filter(|(_, a, _)| tag.is_none_or(|t| a.tags.iter().any(|x| x == t)))
            .filter_map(|(i, a, phrases)| {
                let score = phrases
                    .iter()
                    .map(|p| overlap(p, &a.tags, &said, &rarity))
                    .max()
                    .unwrap_or(0);
                (score > 0).then_some((i, score))
            })
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        scored.truncate(most);
        scored
    }

    /// Every word some action is said with.
    #[must_use]
    pub fn vocabulary(&self) -> std::collections::HashSet<&str> {
        self.actions
            .iter()
            .flat_map(|a| a.phrases.iter())
            .flat_map(|p| p.pieces.iter())
            .filter_map(|p| match p {
                Piece::Word(w) => Some(w.as_str()),
                Piece::Slot(..) => None,
            })
            .collect()
    }

    /// How rare each word is across the phrases: a word in few actions says
    /// more about which action is meant. Per mille, 1000 for a word in one.
    fn rarity(&self) -> HashMap<&str, u32> {
        let mut seen: HashMap<&str, u32> = HashMap::new();
        for (_, _, phrases) in self.offered() {
            let mut words: Vec<&str> = phrases
                .iter()
                .flat_map(|p| p.pieces.iter())
                .filter_map(|p| match p {
                    Piece::Word(w) => Some(w.as_str()),
                    Piece::Slot(..) => None,
                })
                .collect();
            words.sort_unstable();
            words.dedup();
            for w in words {
                let n = seen.entry(w).or_default();
                *n = n.saturating_add(1);
            }
        }
        seen.into_iter()
            .map(|(w, n)| (w, 1000u32.checked_div(n).unwrap_or(1000)))
            .collect()
    }

    /// The store as text, as `parse` reads it.
    #[must_use]
    pub fn save(&self) -> String {
        let mut text = String::new();
        for a in &self.actions {
            let _ = writeln!(text, "{}", a.name);
            for s in &a.say {
                let _ = writeln!(text, "  say {s}");
            }
            if !a.tags.is_empty() {
                let _ = writeln!(text, "  tag {}", a.tags.join(" "));
            }
            if !a.need.is_empty() {
                let _ = writeln!(text, "  need {}", a.need.join(" "));
            }
            for step in &a.steps {
                let _ = writeln!(text, "  {}", step.line());
            }
            for c in &a.check {
                let _ = writeln!(text, "  check {c}");
            }
            if let Some(t) = &a.tell {
                let _ = writeln!(text, "  tell {t}");
            }
            if let Some(p) = &a.place {
                let _ = writeln!(text, "  in {p}");
            }
            for (slot, line) in &a.lists {
                let _ = writeln!(text, "  list {slot} {line}");
            }
            for (slot, line) in &a.called {
                let _ = writeln!(text, "  called {slot} {line}");
            }
            if let Some(t) = &a.title {
                let _ = writeln!(text, "  title {t}");
            }
            if let Some(t) = &a.show {
                let _ = writeln!(text, "  show {t}");
            }
            for u in &a.undo {
                let _ = writeln!(text, "  undo {u}");
            }
            text.push('\n');
        }
        text
    }
}

fn set_field(action: &mut Action, key: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{key} has nothing after it"));
    }
    match key {
        "say" => {
            for part in value.split(" | ") {
                action.phrases.extend(phrases(part)?);
            }
            action.say.push(value.to_owned());
        }
        "tag" => action
            .tags
            .extend(value.split_whitespace().map(str::to_owned)),
        "need" => action
            .need
            .extend(value.split_whitespace().map(str::to_owned)),
        "run" => action.steps.push(Step::Run(value.to_owned())),
        "set" => {
            let (name, line) = value.split_once(' ').unwrap_or((value, ""));
            let named = !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !name.starts_with(|c: char| c.is_ascii_digit());
            if !named || line.trim().is_empty() {
                return Err("set wants a name and a shell line".to_owned());
            }
            action.steps.push(Step::Set {
                name: name.to_owned(),
                line: line.trim().to_owned(),
            });
        }
        "call" | "read" => {
            let mut parts = value.splitn(3, ' ');
            let (Some(server), Some(tool)) = (parts.next(), parts.next()) else {
                return Err(format!("{key} wants a server and a tool"));
            };
            let args = parts.next().unwrap_or("{}").trim();
            serde_json::from_str::<serde_json::Value>(args)
                .map_err(|e| format!("the arguments of {tool} are not JSON: {e}"))?;
            action.steps.push(Step::Call {
                server: server.to_owned(),
                tool: tool.to_owned(),
                args: args.to_owned(),
                print: key == "read",
            });
        }
        "check" => action.check.push(value.to_owned()),
        "tell" => action.tell = Some(value.to_owned()),
        "in" => action.place = Some(value.to_owned()),
        "list" => action.lists.push(slot_line(key, value)?),
        "called" => action.called.push(slot_line(key, value)?),
        "title" => action.title = Some(value.to_owned()),
        "show" => action.show = Some(value.to_owned()),
        "undo" => action.undo.push(value.to_owned()),
        other => return Err(format!("no field called {other}")),
    }
    Ok(())
}

/// A field that is a slot's name and then a shell line.
fn slot_line(field: &str, value: &str) -> Result<(String, String), String> {
    let (slot, line) = value.split_once(' ').unwrap_or((value, ""));
    if line.trim().is_empty() {
        return Err(format!("{field} wants a slot's name and a shell line"));
    }
    Ok((slot.to_owned(), line.trim().to_owned()))
}

/// Spells out one phrase with choices and optional words into every plain
/// phrase it stands for.
///
/// # Errors
/// When brackets do not close or it stands for too many phrases.
pub fn phrases(text: &str) -> Result<Vec<Phrase>, String> {
    let mut all: Vec<Vec<Piece>> = vec![Vec::new()];
    for unit in units(text)? {
        let choices: Vec<Vec<Piece>> = match unit {
            Unit::One(piece) => vec![vec![piece]],
            Unit::Choice(options, optional) => {
                let mut c: Vec<Vec<Piece>> = options.iter().map(|o| words(o)).collect();
                if optional {
                    c.push(Vec::new());
                }
                c
            }
        };
        let mut next = Vec::with_capacity(all.len().saturating_mul(choices.len()));
        for head in &all {
            for tail in &choices {
                let mut joined = head.clone();
                joined.extend(tail.iter().cloned());
                next.push(joined);
            }
        }
        if next.len() > MAX_PHRASES {
            return Err(format!("stands for more than {MAX_PHRASES} phrases"));
        }
        all = next;
    }
    Ok(all
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|pieces| Phrase { pieces })
        .collect())
}

enum Unit {
    One(Piece),
    /// The options, and whether none of them is also fine.
    Choice(Vec<String>, bool),
}

/// Splits a phrase into words, slots, `(a|b)` choices and `[x]` options.
fn units(text: &str) -> Result<Vec<Unit>, String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (open, close, optional) = match rest.chars().next() {
            Some('(') => ('(', ')', false),
            Some('[') => ('[', ']', true),
            Some('{') => ('{', '}', false),
            _ => {
                let end = rest.find([' ', '(', '[', '{']).unwrap_or(rest.len());
                let (word, after) = rest.split_at(end);
                out.extend(words(word).into_iter().map(Unit::One));
                rest = after.trim_start();
                continue;
            }
        };
        let end = rest
            .find(close)
            .ok_or_else(|| format!("{open} is never closed"))?;
        let inner = rest.get(1..end).unwrap_or_default();
        if inner.contains(['(', '[', '{']) {
            return Err(format!(
                "{open} holds another bracket: write the phrases out"
            ));
        }
        if open == '{' {
            let (name, kind) = inner.split_once(':').unwrap_or((inner, inner));
            // A slot arrives as a $variable: its name is one word.
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(format!(
                    "{{{inner}}} is no slot: a slot is one name, as {{title}} or {{title:text}}; a choice of words is (a|b)"
                ));
            }
            out.push(Unit::One(Piece::Slot(name.to_owned(), kind.to_owned())));
        } else {
            out.push(Unit::Choice(
                inner.split('|').map(|o| o.trim().to_owned()).collect(),
                optional,
            ));
        }
        rest = rest
            .get(end.saturating_add(1)..)
            .unwrap_or_default()
            .trim_start();
    }
    Ok(out)
}

fn words(text: &str) -> Vec<Piece> {
    hear(text)
        .into_iter()
        .map(|s| Piece::Word(s.folded))
        .collect()
}

/// A request as words: punctuation around each dropped, each folded.
fn hear(request: &str) -> Vec<Said> {
    request
        .split_whitespace()
        .filter_map(|w| {
            let raw = w.trim_matches(|c: char| matches!(c, '?' | '!' | ',' | '"' | ';' | ':'));
            let raw = raw.trim_end_matches('.');
            (!raw.is_empty()).then(|| Said {
                raw: raw.to_owned(),
                folded: fold(raw),
            })
        })
        .collect()
}

/// What was said with its spelling put right: a word that no action is
/// said with, and that is one slip from exactly one word that is, is
/// taken for that word. What a slot takes stays as it was written.
fn spelled(mut said: Vec<Said>, known: &std::collections::HashSet<&str>) -> Vec<Said> {
    for word in &mut said {
        let w = word.folded.as_str();
        if w.chars().count() < 4 || known.contains(w) || small(w) {
            continue;
        }
        let mut near = known
            .iter()
            .filter(|k| k.chars().count() >= 4 && crate::fuzzy::slips(w, k) == 1);
        if let (Some(one), None) = (near.next(), near.next()) {
            word.folded = (*one).to_owned();
        }
    }
    said
}

/// The phrase said in full, its slots as they were said.
fn shown(phrase: &Phrase, slots: &[(String, String, String)]) -> String {
    let mut slots = slots.iter();
    let mut text = String::new();
    for piece in &phrase.pieces {
        if !text.is_empty() {
            text.push(' ');
        }
        match piece {
            Piece::Word(w) => text.push_str(w),
            Piece::Slot(name, _) => match slots.next() {
                Some((_, _, said)) => text.push_str(said),
                None => {
                    let _ = write!(text, "{{{name}}}");
                }
            },
        }
    }
    text
}

/// Slots as a line-up fills them: name, kind and the words said.
type Slots = Vec<(String, String, String)>;

/// A search for the cheapest loose fit of one phrase.
struct Search<'a> {
    /// The action's own words and tags.
    own: &'a [&'a str],
    /// Whether the phrase has a telling word: one of them has to be said
    /// then, and a slot alone is no fit ("install {package}" is not what
    /// "play silicon valley" says).
    wordy: bool,
    steps: u32,
    best: Option<(Sofar, Slots)>,
}

impl Search<'_> {
    /// Whether a word said that the phrase does not have may be passed
    /// over: a small word, or one of the action's own.
    fn passable(&self, s: &Said) -> bool {
        small(&s.folded) || self.own.contains(&s.folded.as_str())
    }
}

/// What a fit has come to part of the way through.
#[derive(Debug, Clone, Copy, Default)]
struct Sofar {
    cost: u32,
    /// A telling word of the phrase was said, or a slot was filled in a
    /// phrase that has none.
    hit: bool,
    /// A telling word of the phrase went unsaid.
    missing: bool,
    /// A telling word went unsaid before anything of the phrase was said
    /// or a slot filled: the phrase lost its head ("write a haiku about my
    /// tv" for "play {title} on tv"), not its tail ("play mr robot").
    headless: bool,
}

impl Sofar {
    const fn more(self, cost: u32) -> Self {
        Self {
            cost: self.cost.saturating_add(cost),
            ..self
        }
    }
}

/// Tries every way a phrase fits what was said, keeping the cheapest.
fn loose_walk(
    pieces: &[Piece],
    said: &[Said],
    so_far: Sofar,
    slots: &mut Slots,
    search: &mut Search<'_>,
) {
    search.steps = search.steps.saturating_add(1);
    let beaten = search
        .best
        .as_ref()
        .is_some_and(|(best, _)| so_far.cost >= best.cost);
    if search.steps > MAX_STEPS || so_far.cost > MAX_LOOSE || beaten {
        return;
    }
    let Some((piece, later)) = pieces.split_first() else {
        return loose_end(said, so_far, slots, search);
    };
    match piece {
        Piece::Word(w) => {
            if let Some((first, rest)) = said.split_first() {
                if first.folded == *w {
                    let hit = so_far.hit || !small(w);
                    loose_walk(later, rest, Sofar { hit, ..so_far }, slots, search);
                } else if filler(&first.folded) {
                    loose_walk(pieces, rest, so_far, slots, search);
                } else if search.passable(first) {
                    loose_walk(pieces, rest, so_far.more(1), slots, search);
                }
            }
            // The word of the phrase goes unsaid.
            let next = if filler(w) {
                so_far
            } else if small(w) {
                so_far.more(1)
            } else {
                Sofar {
                    missing: true,
                    headless: so_far.headless || (!so_far.hit && slots.is_empty()),
                    ..so_far.more(2)
                }
            };
            loose_walk(later, said, next, slots, search);
        }
        Piece::Slot(name, kind) => {
            let most = said.len().min(MAX_SPAN);
            for take in (1..=most).rev() {
                let (span, rest) = said.split_at(take);
                // A slot is what something is called: small words alone
                // are not that.
                if span.iter().all(|s| small(&s.folded)) {
                    continue;
                }
                let text = span
                    .iter()
                    .map(|s| s.raw.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !crate::slots::shaped(kind, &text) {
                    continue;
                }
                slots.push((name.clone(), kind.clone(), text));
                let hit = so_far.hit || !search.wordy;
                loose_walk(later, rest, Sofar { hit, ..so_far }, slots, search);
                slots.pop();
            }
        }
    }
}

/// The phrase is at its end: what is left of what was said has to be
/// passed over, and the fit is kept when it is the cheapest yet.
fn loose_end(said: &[Said], so_far: Sofar, slots: &Slots, search: &mut Search<'_>) {
    let mut total = so_far;
    for s in said {
        if filler(&s.folded) {
            continue;
        }
        if !search.passable(s) {
            return;
        }
        total = total.more(1);
    }
    let better = search
        .best
        .as_ref()
        .is_none_or(|(best, _)| total.cost < best.cost);
    if total.hit && total.cost <= MAX_LOOSE && better {
        search.best = Some((total, slots.clone()));
    }
}

/// A word in the one form phrases are compared in: small letters, no
/// apostrophe, and one spelling for words that mean the same here.
#[must_use]
pub fn fold(word: &str) -> String {
    let lower: String = word
        .chars()
        .filter(|c| *c != '\'' && *c != '\u{2019}')
        .flat_map(char::to_lowercase)
        .collect();
    let same = match lower.as_str() {
        "television" | "telly" => "tv",
        "wi-fi" => "wifi",
        "light" => "lights",
        "whats" => "what",
        "switch" | "shut" => "turn",
        "enable" => "on",
        "disable" => "off",
        other => other,
    };
    same.to_owned()
}

/// Whether a line asks something instead of ordering it: its first word
/// that is not filler is one a question starts with.
#[must_use]
pub fn asks(line: &str) -> bool {
    hear(line)
        .iter()
        .find(|s| !filler(&s.folded))
        .is_some_and(|s| question(&s.folded))
}

/// Whether a line asks for more than one thing, joined by a word.
#[must_use]
pub fn joins(line: &str) -> bool {
    hear(line)
        .iter()
        .any(|s| matches!(s.folded.as_str(), "and" | "then" | "also" | "plus"))
}

/// Words a question starts with.
fn question(word: &str) -> bool {
    matches!(
        word,
        "are"
            | "did"
            | "do"
            | "does"
            | "how"
            | "is"
            | "should"
            | "was"
            | "what"
            | "when"
            | "where"
            | "which"
            | "who"
            | "why"
            | "will"
    )
}

/// Words a person adds that change nothing about what is asked.
#[must_use]
pub fn filler(word: &str) -> bool {
    matches!(
        word,
        "a" | "an"
            | "can"
            | "could"
            | "hey"
            | "i"
            | "just"
            | "me"
            | "my"
            | "now"
            | "please"
            | "the"
            | "would"
            | "you"
    )
}

/// Words that are in sentences about anything: sharing them says nothing
/// about which action a request means.
fn small(word: &str) -> bool {
    filler(word)
        || question(word)
        || matches!(
            word,
            "all"
                | "and"
                | "any"
                | "as"
                | "at"
                | "be"
                | "by"
                | "down"
                | "every"
                | "for"
                | "from"
                | "here"
                | "if"
                | "in"
                | "into"
                | "it"
                | "its"
                | "like"
                | "many"
                | "much"
                | "no"
                | "not"
                | "of"
                | "off"
                | "on"
                | "or"
                | "out"
                | "so"
                | "some"
                | "that"
                | "there"
                | "these"
                | "this"
                | "those"
                | "through"
                | "to"
                | "up"
                | "using"
                | "via"
                | "with"
        )
}

/// Lines a phrase up with what was said. Words must come in order; filler
/// may be said anywhere outside a slot and left out of the phrase; a slot
/// takes one word or more.
fn line_up(pieces: &[Piece], said: &[Said]) -> Option<Vec<(String, String, String)>> {
    let mut steps = 0u32;
    let mut slots = Vec::new();
    walk(pieces, said, &mut slots, &mut steps).then_some(slots)
}

fn walk(
    pieces: &[Piece],
    said: &[Said],
    slots: &mut Vec<(String, String, String)>,
    steps: &mut u32,
) -> bool {
    *steps = steps.saturating_add(1);
    if *steps > MAX_STEPS {
        return false;
    }
    let Some((piece, later)) = pieces.split_first() else {
        return said.iter().all(|s| filler(&s.folded));
    };
    match piece {
        Piece::Word(w) => {
            if let Some((first, rest)) = said.split_first() {
                if first.folded == *w && walk(later, rest, slots, steps) {
                    return true;
                }
                // Filler said where the phrase has none.
                if filler(&first.folded) && first.folded != *w && walk(pieces, rest, slots, steps) {
                    return true;
                }
            }
            // Filler in the phrase that was not said.
            filler(w) && walk(later, said, slots, steps)
        }
        Piece::Slot(name, kind) => {
            let most = said.len().min(MAX_SPAN);
            // The longest span first: "trees of doom" before "trees".
            for take in (1..=most).rev() {
                let (span, rest) = said.split_at(take);
                let text = span
                    .iter()
                    .map(|s| s.raw.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !crate::slots::shaped(kind, &text) {
                    continue;
                }
                slots.push((name.clone(), kind.clone(), text));
                if walk(later, rest, slots, steps) {
                    return true;
                }
                slots.pop();
            }
            false
        }
    }
}

/// How much of a phrase and of a request are the same words, 0 to 1000,
/// rare words counting for more.
fn overlap(phrase: &Phrase, tags: &[String], said: &[String], rarity: &HashMap<&str, u32>) -> u32 {
    let worth = |w: &str| rarity.get(w).copied().unwrap_or(1000);
    let mut wanted: Vec<&str> = phrase
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Word(w) if !filler(w) => Some(w.as_str()),
            _ => None,
        })
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let total: u32 = wanted.iter().map(|w| worth(w)).sum();
    let shared: u32 = wanted
        .iter()
        .filter(|w| said.iter().any(|s| s == *w))
        .map(|w| worth(w))
        .sum();
    // A tag said aloud ("tv", "wifi") counts a little even when no phrase
    // has the word.
    let tagged: u32 = tags
        .iter()
        .filter(|t| said.iter().any(|s| s == *t) && !wanted.contains(&t.as_str()))
        .map(|_| 150)
        .sum();
    let said_total: u32 = said.iter().map(|w| worth(w)).sum();
    if total == 0 || said_total == 0 || shared.saturating_add(tagged) == 0 {
        return 0;
    }
    // "delete the empty files in this folder" is not near "what is the
    // weather like this week" for sharing "this": a word that tells
    // actions apart has to be shared, or a tag said.
    let telling = wanted
        .iter()
        .any(|w| !small(w) && said.iter().any(|s| s == *w));
    if !telling && tagged == 0 {
        return 0;
    }
    // Shared weight over the phrase, and over the request: both matter.
    let of_phrase = shared.saturating_mul(1000).checked_div(total).unwrap_or(0);
    let of_said = shared
        .saturating_mul(1000)
        .checked_div(said_total)
        .unwrap_or(0);
    (of_phrase.saturating_add(of_said) / 2)
        .saturating_add(tagged)
        .min(1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
tv-off
  say turn off [my] tv | turn [my] tv off | tv off
  tag tv openair
  run tv power off
  check tv power is off

tv-volume
  say (turn|set) [my] tv volume to {percent} | tv volume {percent}
  tag tv
  run tv volume \"$percent\"

open-app
  say open {app}
  run gtk-launch \"$app\"

open-site
  say open {site} in [my] browser | open {site}
  run xdg-open \"$site\"

mac-open
  say open {name:text} on [my] (mac|macbook)
  run ssh mac open -a \"$name\"
";

    fn store() -> Store {
        let (s, problems) = Store::parse(TEXT);
        assert_eq!(problems, Vec::<String>::new());
        s
    }

    fn top(request: &str) -> Option<(String, Vec<(String, String)>)> {
        let s = store();
        let l = s.lineups(request, None).into_iter().next()?;
        let name = s.actions.get(l.action)?.name.clone();
        Some((name, l.slots.into_iter().map(|(n, _, v)| (n, v)).collect()))
    }

    #[test]
    fn a_phrase_spells_out_its_choices() {
        let p = phrases("(turn|set) [my] tv volume to {percent}").unwrap_or_default();
        let texts: Vec<String> = p.iter().map(Phrase::text).collect();
        assert_eq!(
            texts,
            [
                "turn my tv volume to {percent}",
                "turn tv volume to {percent}",
                "set my tv volume to {percent}",
                "set tv volume to {percent}",
            ]
        );
        assert!(phrases("(turn off").is_err());
        assert!(phrases("open {site} [in [my] browser]").is_err());
    }

    #[test]
    fn a_request_lines_up_with_its_phrase() {
        assert_eq!(top("Turn off my TV"), Some(("tv-off".into(), vec![])));
        assert_eq!(
            top("please turn the television off"),
            Some(("tv-off".into(), vec![]))
        );
        assert_eq!(
            top("turn my TV volume to 10%"),
            Some(("tv-volume".into(), vec![("percent".into(), "10%".into())]))
        );
        assert_eq!(top("turn off my toaster"), None);
        // The "my" belongs to the phrase, not to the slot after it.
        assert_eq!(
            top("open my telegram on my mac").map(|t| t.1),
            Some(vec![("name".into(), "my telegram".into())])
        );
    }

    #[test]
    fn the_most_specific_phrase_wins() {
        assert_eq!(
            top("open telegram on my macbook"),
            Some(("mac-open".into(), vec![("name".into(), "telegram".into())]))
        );
        assert_eq!(
            top("open google in my browser"),
            Some(("open-site".into(), vec![("site".into(), "google".into())]))
        );
        // Both open-app and open-site line up; the first declared leads and
        // the resolver of each slot decides which is real.
        let s = store();
        let names: Vec<&str> = s
            .lineups("open Trees of doom", None)
            .iter()
            .filter_map(|l| s.actions.get(l.action).map(|a| a.name.as_str()))
            .collect();
        assert_eq!(names, ["open-app", "open-site"]);
    }

    #[test]
    fn a_slot_keeps_the_words_as_written() {
        assert_eq!(
            top("open Trees of doom"),
            Some((
                "open-app".into(),
                vec![("app".into(), "Trees of doom".into())]
            ))
        );
    }

    #[test]
    fn a_tag_narrows_the_search() {
        let s = store();
        assert_eq!(s.lineups("turn off my TV", Some("openair")).len(), 1);
        assert_eq!(s.lineups("turn off my TV", Some("mail")), []);
    }

    #[test]
    fn the_nearest_actions_come_first() {
        let s = store();
        let near = s.nearest("kill the telly", None, 8);
        let names: Vec<&str> = near
            .iter()
            .filter_map(|(i, _)| s.actions.get(*i).map(|a| a.name.as_str()))
            .collect();
        assert_eq!(names.first(), Some(&"tv-off"));
        assert_eq!(s.nearest("write me a poem", None, 8), []);
    }

    #[test]
    fn what_was_learned_is_found_by_its_own_words_and_offered_for_no_others() {
        let mut s = store();
        let before: Vec<_> = s.nearest("make the tv quiet", None, 5);
        let (learned, _) = Store::parse(
            "tv-quiet\n  say make the tv very quiet now\n  run true\ntv-off\n  say kill the telly\n",
        );
        s.teach(learned);
        // Its own words line up with it, and so does a way of saying an
        // old action that was learned.
        let named = |request: &str| {
            let top = s.lineups(request, None).into_iter().next();
            top.and_then(|l| s.actions.get(l.action))
                .map(|a| a.name.clone())
        };
        assert_eq!(
            named("make the tv very quiet now").as_deref(),
            Some("tv-quiet")
        );
        assert_eq!(named("kill the telly").as_deref(), Some("tv-off"));
        // Near words are offered what they were offered before, as near.
        assert_eq!(s.nearest("make the tv quiet", None, 5), before);
        let given = s.given();
        assert!(given.find("tv-quiet").is_none());
        assert!(!given.save().contains("telly"));
    }

    #[test]
    fn sharing_small_words_alone_is_not_being_near() {
        let (s, _) = Store::parse(
            "weather-week\n  say what is the weather like this week\ntv-off\n  say turn off my tv\n",
        );
        assert_eq!(
            s.nearest("delete the empty files in this folder", None, 5),
            []
        );
        assert_eq!(
            s.nearest("which file in this folder is the biggest", None, 5),
            []
        );
        assert_eq!(s.nearest("put this on the list", None, 5), []);
        let weather = s.nearest("is the weather any good this week", None, 5);
        assert_eq!(weather.first().map(|(i, _)| *i), Some(0));
        let tv = s.nearest("kill the tv", None, 5);
        assert_eq!(tv.first().map(|(i, _)| *i), Some(1));
    }

    #[test]
    fn a_question_is_told_from_an_order() {
        assert!(asks("is the tv on"));
        assert!(asks("hey, what's the weather like?"));
        assert!(!asks("could you turn off my tv"));
        assert!(!asks("kill the telly"));
        assert!(joins("turn off my tv and put on some tunes"));
        assert!(!joins("turn off my tv"));
        let (s, _) = Store::parse("w\n  say what is the weather\nt\n  say turn off [my] tv\n");
        let answers: Vec<bool> = s.actions.iter().map(Action::answers).collect();
        assert_eq!(answers, [true, false]);
    }

    #[test]
    fn a_step_can_be_a_tool_call() {
        let text = "lights\n  say lights {color}\n  call openair openair_home \
                    {\"request\":{\"action\":\"light\",\"rgb\":\"#color_rgb\"}}\n  \
                    read deputy mail_search {\"limit\":5}\n";
        let (s, problems) = Store::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        let steps = s
            .actions
            .first()
            .map(|a| a.steps.clone())
            .unwrap_or_default();
        assert!(matches!(
            steps.first(),
            Some(Step::Call { print: false, .. })
        ));
        assert!(matches!(steps.get(1), Some(Step::Call { print: true, .. })));
        assert_eq!(Store::parse(&s.save()).0.actions, s.actions);
        // Arguments that are not JSON are refused when the store is read.
        assert_eq!(Store::parse("x\n  call a b {nope\n").1.len(), 1);
    }

    #[test]
    fn a_step_can_name_what_it_prints() {
        let text =
            "a\n  say go\n  set lights echo '[\"x\"]'\n  call s t {\"devices\":\"#lights\"}\n";
        let (s, problems) = Store::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        let steps = &s
            .actions
            .first()
            .map(|a| a.steps.clone())
            .unwrap_or_default();
        assert_eq!(
            steps.first(),
            Some(&Step::Set {
                name: "lights".to_owned(),
                line: "echo '[\"x\"]'".to_owned()
            })
        );
        assert_eq!(s.save().trim_end(), text.trim_end());
        let (_, problems) = Store::parse("a\n  say go\n  set 9x echo\n");
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn the_store_round_trips() {
        let s = store();
        let (again, problems) = Store::parse(&s.save());
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(again.actions, s.actions);
    }

    #[test]
    fn a_bad_line_is_reported_and_the_rest_kept() {
        let (s, problems) = Store::parse("  say orphan\nx\n  nope y\n  run true\n");
        assert_eq!(s.actions.len(), 1);
        assert_eq!(problems.len(), 2);
    }
}

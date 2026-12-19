//! Slots: the parts of a request that vary, and what each resolves to.
//!
//! A slot has a kind. The kind says which words it accepts and what they
//! mean on this machine now: a colour is its red, green and blue; an app is
//! a desktop entry that is installed today; a Bluetooth device is one that
//! is paired. Nothing is listed ahead of time, so a new app or device is
//! known the moment it exists and a removed one is gone.
//!
//! A resolved slot becomes environment variables for the action's steps:
//! `$name`, and `$name_part` for the other things the kind knows.

use crate::actions::fold;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The most desktop entries read.
const MAX_APPS: usize = 4096;

/// One installed application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// The desktop entry's id (its file name without `.desktop`).
    pub id: String,
    pub name: String,
}

/// What the machine has, asked when a slot needs it. Tests stand in a fake.
pub trait World {
    fn apps(&self) -> Vec<App>;
    /// Paired Bluetooth devices: address and name.
    fn bluetooth(&self) -> Vec<(String, String)>;
    /// What an action's `list` line prints for a slot: values and names.
    fn listed(&self, _action: &str, _slot: &str, _line: &str) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The value that worked for this slot before which what is said now
    /// can be taken for (the same words, a slip, a word more).
    fn vouched(&self, _action: &str, _slot: &str, _said: &str) -> Option<String> {
        None
    }
    /// Whether this action has worked here before, with any value.
    fn used(&self, _action: &str) -> bool {
        false
    }
}

/// The variables a slot named `name` of this kind gives for these words, or
/// nothing when the words are not of the kind.
#[must_use]
pub fn resolve(
    world: &dyn World,
    name: &str,
    kind: &str,
    said: &str,
) -> Option<Vec<(String, String)>> {
    let one = |v: String| Some(vec![(name.to_owned(), v)]);
    let part = |p: &str| format!("{name}_{p}");
    if kind.contains('|') {
        let want = folded(said);
        return kind
            .split('|')
            .find(|o| folded(o) == want)
            .and_then(|o| one(o.to_owned()));
    }
    match kind {
        "color" | "colour" => {
            let (r, g, b) = color(&folded(said))?;
            Some(vec![
                (name.to_owned(), folded(said)),
                (part("rgb"), format!("[{r},{g},{b}]")),
                (part("hex"), format!("{r:02x}{g:02x}{b:02x}")),
            ])
        }
        "percent" => percent(said).and_then(|n| one(n.to_string())),
        "number" => said
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(|n| one(n.to_string())),
        "onoff" => match folded(said).as_str() {
            "on" => one("on".into()),
            "off" => one("off".into()),
            _ => None,
        },
        "profile" => profile(&folded(said)).and_then(|p| one(p.to_owned())),
        "site" => site(said).and_then(one),
        "post" => post(said).and_then(one),
        "keys" => keys(said).and_then(one),
        "app" => {
            let apps = world.apps();
            let app = pick_named(&apps, said, |a| a.name.as_str())?;
            Some(vec![
                (name.to_owned(), app.id.clone()),
                (part("name"), app.name.clone()),
            ])
        }
        "bluetooth" => {
            let devices = world.bluetooth();
            let (address, called) = pick_named(&devices, said, |d| d.1.as_str())?;
            Some(vec![
                (name.to_owned(), address.clone()),
                (part("name"), called.clone()),
            ])
        }
        // Anything else is taken as said: a title, a place, a search.
        _ => (!said.trim().is_empty()).then(|| vec![(name.to_owned(), said.trim().to_owned())]),
    }
}

/// Nothing: what a kind that is settled by its words alone is asked with.
struct Nowhere;

impl World for Nowhere {
    fn apps(&self) -> Vec<App> {
        Vec::new()
    }
    fn bluetooth(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// Whether words could be a slot of this kind, as far as the words alone
/// say: "off the" is no `onoff`, so a phrase is not lined up that way.
/// A kind that takes anything, or that only the machine can settle, is
/// never refused here.
#[must_use]
pub fn shaped(kind: &str, said: &str) -> bool {
    let closed = kind.contains('|')
        || matches!(
            kind,
            "color" | "colour" | "percent" | "number" | "onoff" | "profile" | "post" | "keys"
        );
    !closed || resolve(&Nowhere, "x", kind, said).is_some()
}

/// Whether a kind is settled by the words alone, with no look at the
/// machine: such a slot can be resolved in the gate.
#[must_use]
pub fn cheap(kind: &str) -> bool {
    !matches!(kind, "app" | "bluetooth")
}

/// Words folded and joined by single spaces.
fn folded(text: &str) -> String {
    text.split_whitespace()
        .map(|w| fold(w.trim_matches(|c: char| !c.is_alphanumeric() && c != '%')))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The one thing whose name is what was said: the same words, or else the
/// only name that holds every word said. Two that fit equally are no answer.
pub(crate) fn pick_named<'a, T>(
    things: &'a [T],
    said: &str,
    name: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    let want = folded(said);
    if want.is_empty() {
        return None;
    }
    if let Some(exact) = things.iter().find(|t| folded(name(t)) == want) {
        return Some(exact);
    }
    let words: Vec<&str> = want.split(' ').collect();
    let mut holding = things.iter().filter(|t| {
        let has = folded(name(t));
        let has: Vec<&str> = has.split(' ').collect();
        words.iter().all(|w| has.contains(w))
    });
    let first = holding.next()?;
    holding.next().is_none().then_some(first)
}

fn color(name: &str) -> Option<(u8, u8, u8)> {
    Some(match name {
        "red" => (255, 0, 0),
        "green" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "white" => (255, 255, 255),
        "warm white" | "warm" => (255, 180, 107),
        "yellow" => (255, 255, 0),
        "orange" => (255, 128, 0),
        "purple" | "violet" => (128, 0, 255),
        "pink" => (255, 64, 160),
        "cyan" | "teal" => (0, 255, 255),
        "magenta" => (255, 0, 255),
        "amber" => (255, 191, 0),
        "lime" => (128, 255, 0),
        "gold" => (255, 215, 0),
        _ => return None,
    })
}

/// `10%`, `10`, `10 percent`: a whole number from 0 to 100.
fn percent(said: &str) -> Option<u8> {
    let text = folded(said);
    let digits = text
        .trim_end_matches("percent")
        .trim()
        .trim_end_matches('%')
        .trim();
    digits.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn profile(name: &str) -> Option<&'static str> {
    Some(match name {
        "balanced" | "balance" | "normal" => "balanced",
        "performance" | "fast" | "high performance" => "performance",
        "power-saver" | "power saver" | "powersave" | "saver" | "battery saver" => "power-saver",
        _ => return None,
    })
}

/// A link to a post on X (`x.com/NAME/status/NUMBER`, or the same on
/// twitter.com), as one address with its scheme. Nothing else is one.
fn post(said: &str) -> Option<String> {
    let link = said.trim();
    if link.contains(char::is_whitespace) {
        return None;
    }
    let bare = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let (host, path) = bare.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = ["www.", "mobile.", "m."]
        .iter()
        .find_map(|sub| host.strip_prefix(sub))
        .unwrap_or(&host);
    if host != "x.com" && host != "twitter.com" {
        return None;
    }
    let mut parts = path.split('/');
    let (name, status, number) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = number.split(['?', '#']).next().unwrap_or("");
    let fine = !name.is_empty()
        && matches!(status, "status" | "statuses")
        && !digits.is_empty()
        && digits.len() <= 25
        && digits.chars().all(|c| c.is_ascii_digit());
    fine.then(|| format!("https://{bare}"))
}

/// A key combination as it is said: super, shift, ctrl or alt (one or
/// more, by any of their names) and exactly one key, with `+`, "and" or
/// "plus" between them or nothing. Kept as said, for the helper that
/// writes the binding; any other words are no key combination.
fn keys(said: &str) -> Option<String> {
    const MODS: &[&str] = &[
        "alt", "cmd", "command", "control", "ctrl", "meta", "mod", "opt", "option", "shift",
        "super", "win", "windows",
    ];
    const NAMED: &[&str] = &[
        "backspace",
        "comma",
        "delete",
        "dot",
        "down",
        "end",
        "enter",
        "equal",
        "equals",
        "esc",
        "escape",
        "home",
        "insert",
        "left",
        "minus",
        "period",
        "print",
        "return",
        "right",
        "semicolon",
        "slash",
        "space",
        "spacebar",
        "tab",
        "up",
    ];
    const MOST: usize = 8;
    let folded = said.to_lowercase().replace('+', " ");
    if folded.split_whitespace().count() > MOST {
        return None;
    }
    let (mut mods, mut key) = (0u32, 0u32);
    for word in folded.split_whitespace().take(MOST) {
        if matches!(word, "and" | "plus" | "then") {
            continue;
        }
        if MODS.contains(&word) {
            mods = mods.saturating_add(1);
            continue;
        }
        let mut letters = word.chars();
        let single = matches!(
            (letters.next(), letters.next()),
            (Some(c), None) if c.is_ascii_alphanumeric() || ",./;=".contains(c)
        );
        let function = word
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=12).contains(&n));
        if !(single || function || NAMED.contains(&word)) {
            return None;
        }
        key = key.saturating_add(1);
    }
    (mods >= 1 && key == 1).then(|| said.trim().to_owned())
}

/// A site by its everyday name, or an address as given.
fn site(said: &str) -> Option<String> {
    let name = folded(said);
    let known = match name.as_str() {
        "google" => "https://www.google.com",
        "youtube" => "https://www.youtube.com",
        "github" => "https://github.com",
        "gmail" => "https://mail.google.com",
        "google maps" | "maps" => "https://www.google.com/maps",
        "wikipedia" => "https://en.wikipedia.org",
        "reddit" => "https://www.reddit.com",
        "amazon" => "https://www.amazon.com",
        "netflix" => "https://www.netflix.com",
        "chatgpt" => "https://chatgpt.com",
        "claude" => "https://claude.ai",
        "hacker news" => "https://news.ycombinator.com",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.to_owned());
    }
    let word = said.trim();
    let address = word.contains('.')
        && !word.contains(char::is_whitespace)
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c));
    address.then(|| {
        if word.contains("://") {
            word.to_owned()
        } else {
            format!("https://{word}")
        }
    })
}

/// The machine itself.
#[derive(Debug, Default)]
pub struct Here;

/// How long a list a command printed is believed, in seconds.
const LIST_FOR: u64 = 600;
/// The most values a list holds.
const MAX_LISTED: usize = 5000;

/// A list's lines as values and names: `value`, or `value<TAB>name`.
fn list_items(text: &str) -> Vec<(String, String)> {
    text.lines()
        .take(MAX_LISTED)
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (value, name) = l.split_once('\t').unwrap_or((l, l));
            (value.trim().to_owned(), name.trim().to_owned())
        })
        .collect()
}

impl World for Here {
    fn listed(&self, action: &str, slot: &str, line: &str) -> Vec<(String, String)> {
        let dir = crate::util::xdg("XDG_CACHE_HOME", ".cache").join("actionshell/lists");
        let file = dir.join(format!("{action}.{slot}.tsv"));
        let fresh = std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() < LIST_FOR);
        let kept = || list_items(&std::fs::read_to_string(&file).unwrap_or_default());
        if fresh {
            return kept();
        }
        let ran = Command::new("timeout")
            .args(["8", "bash", "-c", line])
            .env("PATH", crate::act::path())
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        match ran {
            Ok(out) if out.status.success() && !out.stdout.is_empty() => {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(&file, &out.stdout);
                list_items(&String::from_utf8_lossy(&out.stdout))
            }
            // What it listed last is better than nothing.
            _ => kept(),
        }
    }

    fn vouched(&self, action: &str, slot: &str, said: &str) -> Option<String> {
        crate::learn::vouched(action, slot, said)
    }

    fn used(&self, action: &str) -> bool {
        crate::learn::has_worked(action)
    }

    fn apps(&self) -> Vec<App> {
        let mut apps: Vec<App> = Vec::new();
        for dir in app_dirs() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten().take(MAX_APPS) {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "desktop") || apps.len() >= MAX_APPS {
                    continue;
                }
                let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                // The user's own entry hides the system's of the same id.
                if apps.iter().any(|a| a.id == id) {
                    continue;
                }
                if let Some(name) = entry_name(&path) {
                    apps.push(App { id, name });
                }
            }
        }
        apps
    }

    fn bluetooth(&self) -> Vec<(String, String)> {
        let Ok(out) = Command::new("bluetoothctl")
            .arg("devices")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        crate::util::plain(&String::from_utf8_lossy(&out.stdout))
            .lines()
            .filter_map(|l| {
                let mut f = l.trim().splitn(3, ' ');
                (f.next()? == "Device").then_some(())?;
                Some((f.next()?.to_owned(), f.next()?.to_owned()))
            })
            .collect()
    }
}

/// Where desktop entries live, the user's own first.
fn app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![crate::util::xdg("XDG_DATA_HOME", ".local/share").join("applications")];
    let system =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(|d| Path::new(d).join("applications")),
    );
    dirs
}

/// The name of a desktop entry that is meant to be shown.
fn entry_name(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut name = None;
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with('[') {
            if inside {
                break;
            }
            inside = line == "[Desktop Entry]";
        } else if inside {
            if matches!(line, "NoDisplay=true" | "Hidden=true") {
                return None;
            }
            if name.is_none() {
                name = line.strip_prefix("Name=").map(str::to_owned);
            }
        }
    }
    name
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A machine with three apps and two paired devices.
    pub struct Fake;

    impl World for Fake {
        fn apps(&self) -> Vec<App> {
            [
                ("trees", "Trees of Doom"),
                ("org.telegram.desktop", "Telegram Desktop"),
                ("steam", "Steam"),
                ("steam-link", "Steam Link"),
            ]
            .into_iter()
            .map(|(id, name)| App {
                id: id.into(),
                name: name.into(),
            })
            .collect()
        }

        fn bluetooth(&self) -> Vec<(String, String)> {
            vec![
                ("AA:BB".into(), "Parker\u{2019}s AirPods Pro".into()),
                ("CC:DD".into(), "WH-1000XM4".into()),
            ]
        }
    }

    fn get(kind: &str, said: &str) -> Option<Vec<(String, String)>> {
        resolve(&Fake, "x", kind, said)
    }

    fn first(kind: &str, said: &str) -> Option<String> {
        get(kind, said)?.into_iter().next().map(|(_, v)| v)
    }

    #[test]
    fn colours_and_numbers() {
        assert_eq!(
            get("color", "Red"),
            Some(vec![
                ("x".into(), "red".into()),
                ("x_rgb".into(), "[255,0,0]".into()),
                ("x_hex".into(), "ff0000".into()),
            ])
        );
        assert_eq!(get("color", "loud"), None);
        assert_eq!(first("percent", "10%"), Some("10".into()));
        assert_eq!(first("percent", "35 percent"), Some("35".into()));
        assert_eq!(first("percent", "140%"), None);
        assert_eq!(first("onoff", "Off"), Some("off".into()));
        assert_eq!(first("profile", "power saver"), Some("power-saver".into()));
        assert_eq!(
            first("post", "https://x.com/jack/status/20?s=20"),
            Some("https://x.com/jack/status/20?s=20".into())
        );
        assert_eq!(
            first("post", "twitter.com/jack/status/20"),
            Some("https://twitter.com/jack/status/20".into())
        );
        assert_eq!(first("post", "https://x.com/jack"), None);
        assert_eq!(first("post", "https://example.com/jack/status/20"), None);
        assert_eq!(first("post", "x.com/jack/status/20 and more"), None);
        assert_eq!(
            first("keys", "SUPER + SHIFT + Y"),
            Some("SUPER + SHIFT + Y".into())
        );
        assert_eq!(first("keys", "super shift y"), Some("super shift y".into()));
        assert_eq!(
            first("keys", "ctrl and alt plus f5"),
            Some("ctrl and alt plus f5".into())
        );
        assert_eq!(first("keys", "y"), None);
        assert_eq!(first("keys", "super shift"), None);
        assert_eq!(first("keys", "it dark in here"), None);
        assert_eq!(first("keys", "super a b"), None);
    }

    #[test]
    fn a_choice_written_in_the_phrase() {
        assert_eq!(first("enter|exit", "exit"), Some("exit".into()));
        assert_eq!(first("enter|exit", "leave"), None);
    }

    #[test]
    fn apps_by_name() {
        assert_eq!(first("app", "trees of doom"), Some("trees".into()));
        assert_eq!(
            first("app", "telegram"),
            Some("org.telegram.desktop".into())
        );
        // "steam" is one app's whole name; "link" is in only one.
        assert_eq!(first("app", "Steam"), Some("steam".into()));
        assert_eq!(first("app", "link"), Some("steam-link".into()));
        assert_eq!(first("app", "google"), None);
    }

    #[test]
    fn devices_and_sites() {
        assert_eq!(first("bluetooth", "airpods"), Some("AA:BB".into()));
        assert_eq!(first("bluetooth", "speaker"), None);
        assert_eq!(
            first("site", "Google"),
            Some("https://www.google.com".into())
        );
        assert_eq!(
            first("site", "example.org"),
            Some("https://example.org".into())
        );
        assert_eq!(first("site", "trees of doom"), None);
    }

    #[test]
    fn anything_else_is_taken_as_said() {
        assert_eq!(
            first("title", " Silicon Valley "),
            Some("Silicon Valley".into())
        );
        assert_eq!(first("title", "  "), None);
    }
}

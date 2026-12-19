//! Small helpers shared by the modules: paths, text bounding, token estimates.

use std::fmt::Write as _;
use std::path::PathBuf;

/// Sets a field of a JSON object (no-op on anything else; never panics).
pub fn put(v: &mut serde_json::Value, key: &str, val: serde_json::Value) {
    if let Some(map) = v.as_object_mut() {
        map.insert(key.to_owned(), val);
    }
}

/// `$HOME`, or `/` when it is unset (never panics).
#[must_use]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// An XDG base directory with its fallback under `$HOME`.
#[must_use]
pub fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

/// Expands a leading `~/`.
#[must_use]
pub fn expand(path: &str) -> PathBuf {
    path.strip_prefix("~/")
        .map_or_else(|| PathBuf::from(path), |rest| home().join(rest))
}

/// Rough token count of `s`: one token per 3.3 bytes, which errs high for
/// English and fits code. The agent rescales it with what the server reports.
#[must_use]
pub fn est_tokens(s: &str) -> u32 {
    let n = u64::try_from(s.len()).unwrap_or(u64::MAX);
    u32::try_from((n.saturating_mul(10) / 33).saturating_add(1)).unwrap_or(u32::MAX)
}

/// The longest prefix of `s` that is at most `max` bytes and ends on a char
/// boundary.
#[must_use]
pub fn head(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    // At most 3 steps back: a UTF-8 char is at most 4 bytes.
    for _ in 0..4 {
        if s.is_char_boundary(end) {
            break;
        }
        end = end.saturating_sub(1);
    }
    s.get(..end).unwrap_or("")
}

/// The longest suffix of `s` that is at most `max` bytes.
#[must_use]
pub fn tail(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut start = s.len().saturating_sub(max);
    for _ in 0..4 {
        if s.is_char_boundary(start) {
            break;
        }
        start = start.saturating_add(1);
    }
    s.get(start..).unwrap_or("")
}

/// Removes ANSI escape sequences and carriage-return redraws (progress bars),
/// which cost tokens and carry nothing for the model.
#[must_use]
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.split('\n') {
        // Text after the last \r is what a terminal would show.
        let shown = line.trim_end_matches('\r');
        let shown = shown.rsplit('\r').next().unwrap_or(shown);
        strip_ansi_into(shown, &mut out);
        out.push('\n');
    }
    out.pop();
    out
}

fn strip_ansi_into(s: &str, out: &mut String) {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in @..~
            Some('[') => {
                for d in chars.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
            // OSC: up to BEL or ST
            Some(']') => {
                while let Some(d) = chars.next() {
                    if d == '\u{7}' || (d == '\u{1b}' && chars.peek() == Some(&'\\')) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Bounds a tool result for the model: plain text, runs of 3+ identical lines
/// folded, then head and tail kept around a marker when it is still over
/// `max` bytes.
#[must_use]
pub fn bound(s: &str, max: usize) -> String {
    let text = plain(s);
    let folded = fold_repeats(&text);
    if folded.len() <= max {
        return folded;
    }
    let keep_head = max.saturating_mul(2) / 3;
    let keep_tail = max.saturating_sub(keep_head);
    let h = head(&folded, keep_head);
    let t = tail(&folded, keep_tail);
    let cut = folded.len().saturating_sub(h.len()).saturating_sub(t.len());
    format!("{h}\n[... {cut} bytes cut; narrow the command or page with offset ...]\n{t}")
}

fn fold_repeats(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev: Option<&str> = None;
    let mut run = 0usize;
    for line in s.lines() {
        if prev == Some(line) {
            run = run.saturating_add(1);
            continue;
        }
        flush_run(&mut out, run);
        out.push_str(line);
        out.push('\n');
        prev = Some(line);
        run = 0;
    }
    flush_run(&mut out, run);
    if !s.ends_with('\n') {
        out.pop();
    }
    out
}

fn flush_run(out: &mut String, run: usize) {
    if run >= 2 {
        let _ = writeln!(out, "[... same line {run} more times]");
    } else if run == 1 {
        // A single repeat is cheaper written out than described.
        if let Some(last) = out.trim_end_matches('\n').rsplit('\n').next() {
            let last = last.to_owned();
            out.push_str(&last);
            out.push('\n');
        }
    }
}

/// Seconds since the Unix epoch.
#[must_use]
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A setting of bs's from the environment: `BS_NAME`, or `IMP_NAME`, as
/// it was called when this was imp (a shell opened before the change of
/// name still says it that way).
///
/// # Errors
/// When neither is set, or the value is not Unicode.
pub fn var(name: &str) -> Result<String, std::env::VarError> {
    std::env::var(format!("BS_{name}")).or_else(|_| std::env::var(format!("IMP_{name}")))
}

/// [`var`], for a value that may be any bytes.
#[must_use]
pub fn var_os(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(format!("BS_{name}")).or_else(|| std::env::var_os(format!("IMP_{name}")))
}

/// Opt-outs in either host take precedence over defaults and affirmative flags.
#[must_use]
pub fn disabled(name: &str) -> bool {
    ["ACTIONSHELLENGINE", "BS", "IMP"].iter().any(|prefix| {
        std::env::var(format!("{prefix}_{name}")).is_ok_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "off" | "false" | "0" | "no"
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_progress() {
        assert_eq!(plain("\u{1b}[1;32mok\u{1b}[0m"), "ok");
        assert_eq!(plain("10%\r50%\r100%\ndone"), "100%\ndone");
    }

    #[test]
    fn folds_repeats() {
        assert_eq!(
            fold_repeats("a\na\na\na\nb"),
            "a\n[... same line 3 more times]\nb"
        );
        assert_eq!(fold_repeats("a\na\nb\n"), "a\na\nb\n");
    }

    #[test]
    fn bounds_long_text() {
        let long = "x".repeat(10_000);
        let b = bound(&long, 1000);
        assert!(b.len() < 1200);
        assert!(b.contains("bytes cut"));
    }

    #[test]
    fn head_tail_respect_char_boundaries() {
        let s = "héllo";
        assert_eq!(head(s, 2), "h");
        assert_eq!(tail(s, 4), "llo");
    }
}

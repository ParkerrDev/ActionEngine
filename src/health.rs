//! Whether an action's record has worked as it stands. It decides what a
//! failure is: a record that never once worked is what is wrong, and is
//! repaired; one that worked the last time has most likely met a device
//! that is off or a service that is down, and says so at once.

use std::fmt::Write as _;
use std::path::PathBuf;

/// What is known of a record as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// It never ran as it stands: a failure is the record's.
    New,
    /// It worked the last time.
    Worked,
    /// It worked before and failed the last time.
    Failed,
    /// A repair was tried on it and found nothing to correct.
    Tried,
}

impl Health {
    const fn word(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Worked => "worked",
            Self::Failed => "failed",
            Self::Tried => "tried",
        }
    }

    fn parse(word: &str) -> Self {
        match word {
            "worked" => Self::Worked,
            "failed" => Self::Failed,
            "tried" => Self::Tried,
            _ => Self::New,
        }
    }
}

/// The most records remembered: the oldest are dropped.
const MOST: usize = 2000;

fn file() -> PathBuf {
    crate::util::xdg("XDG_STATE_HOME", ".local/state").join("actionshell/health.tsv")
}

/// A record's text as a short mark (FNV-1a): a record that was edited is
/// a new record.
fn mark(record: &str) -> String {
    let hash = record.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// What `text` (the file) says of the record of this name.
fn read(text: &str, name: &str, record: &str) -> Health {
    let mark = mark(record);
    text.lines()
        .take(MOST)
        .find_map(|line| {
            let mut fields = line.split('\t');
            (fields.next()? == name).then(|| (fields.next(), fields.next()))
        })
        .map_or(Health::New, |(was, word)| {
            if was == Some(mark.as_str()) {
                Health::parse(word.unwrap_or(""))
            } else {
                Health::New
            }
        })
}

/// The file with this record's line put last and the oldest dropped.
fn written(text: &str, name: &str, record: &str, health: Health) -> String {
    let rest: Vec<&str> = text
        .lines()
        .filter(|line| line.split('\t').next() != Some(name))
        .collect();
    let skip = rest.len().saturating_add(1).saturating_sub(MOST);
    let mut out = String::new();
    for line in rest.iter().skip(skip) {
        let _ = writeln!(out, "{line}");
    }
    let _ = writeln!(out, "{name}\t{}\t{}", mark(record), health.word());
    out
}

/// What is known of the action `name` with this record.
#[must_use]
pub fn of(name: &str, record: &str) -> Health {
    read(
        &std::fs::read_to_string(file()).unwrap_or_default(),
        name,
        record,
    )
}

/// Notes how the record did. Nothing is written when it is already so.
///
/// # Errors
/// When the file cannot be written.
pub fn set(name: &str, record: &str, health: Health) -> std::io::Result<()> {
    let path = file();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if read(&text, name, record) == health {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, written(&text, name, record, health))?;
    std::fs::rename(&tmp, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_known_by_its_name_and_its_text() {
        let text = written("", "tv-pause", "run tv pause", Health::Worked);
        assert_eq!(read(&text, "tv-pause", "run tv pause"), Health::Worked);
        // Edited: it has not worked as it stands now.
        assert_eq!(read(&text, "tv-pause", "run tv stop"), Health::New);
        assert_eq!(read(&text, "tv-play", "run tv pause"), Health::New);
        let text = written(&text, "tv-pause", "run tv pause", Health::Failed);
        assert_eq!(read(&text, "tv-pause", "run tv pause"), Health::Failed);
        assert_eq!(text.lines().count(), 1);
        let text = written(&text, "lamp", "run lamp on", Health::Tried);
        assert_eq!(read(&text, "lamp", "run lamp on"), Health::Tried);
        assert_eq!(read(&text, "tv-pause", "run tv pause"), Health::Failed);
    }

    #[test]
    fn the_oldest_records_are_dropped() {
        let mut text = String::new();
        for i in 0..MOST.saturating_add(5) {
            text = written(&text, &format!("a{i}"), "run x", Health::Worked);
        }
        assert_eq!(text.lines().count(), MOST);
        assert_eq!(read(&text, "a0", "run x"), Health::New);
        assert_eq!(read(&text, "a2004", "run x"), Health::Worked);
    }
}

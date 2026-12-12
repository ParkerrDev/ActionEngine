//! Data-only, project-scoped operations. Imported plans never enter a shell.
use crate::engine::{Error, Result, require};
use rustix::fs::{Mode, OFlags, openat};
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use std::path::{Component, Path};

const MAX_BYTES: usize = 8 * 1024 * 1024;

/// A verified reducer on a regular project text file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Count {
    Lines,
    Words,
    Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub op: Count,
    pub path: String,
}

impl Count {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Lines => "lines",
            Self::Words => "words",
            Self::Bytes => "bytes",
        }
    }
    #[must_use]
    pub fn apply(self, text: &str) -> usize {
        match self {
            Self::Lines => text.lines().count(),
            Self::Words => text.split_whitespace().count(),
            Self::Bytes => text.len(),
        }
    }

    /// Independent reference used before accepting a new demonstration.
    #[must_use]
    pub fn check(self, text: &str) -> usize {
        match self {
            Self::Lines => text.split_terminator('\n').count(),
            Self::Words => text
                .split(char::is_whitespace)
                .filter(|part| !part.is_empty())
                .count(),
            Self::Bytes => text
                .chars()
                .fold(0usize, |n, c| n.saturating_add(c.len_utf8())),
        }
    }
}

/// Resolve one component at a time relative to a pinned directory. Refuse
/// symlinks, hidden files, special devices, parent paths and oversized inputs.
/// # Errors
/// Fails closed on unsafe or unreadable inputs.
pub fn project_text(root: &Path, path: &str) -> Result<String> {
    project_text_at(&std::fs::File::open(root)?, path)
}

pub(crate) fn project_text_at(root: &std::fs::File, path: &str) -> Result<String> {
    require(valid(path), "expected a regular project file")?;
    let mut dir = root.try_clone()?;
    let mut parts = Path::new(path).components().peekable();
    for _ in 0..64 {
        let Some(Component::Normal(part)) = parts.next() else {
            return Err(Error::Invalid("invalid relative path"));
        };
        let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        if parts.peek().is_some() {
            flags |= OFlags::DIRECTORY;
        }
        dir = openat(&dir, part, flags, Mode::empty())
            .map_err(std::io::Error::from)?
            .into();
        if parts.peek().is_none() {
            break;
        }
    }
    require(
        parts.peek().is_none() && dir.metadata()?.is_file(),
        "regular files only",
    )?;
    let mut text = String::new();
    dir.take(8_388_609).read_to_string(&mut text)?;
    require(
        text.len() <= MAX_BYTES && !text.contains('\0'),
        "expected UTF-8 text up to 8 MiB",
    )?;
    Ok(text)
}

fn valid(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && path.split('/').all(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && p.chars().all(|c| c.is_alphanumeric() || "-._".contains(c))
        })
}

/// Conservative grammar. Similarity is for discovery, never permission.
#[must_use]
pub fn parse(text: &str) -> Option<Step> {
    if text.len() > 1200 || text.chars().any(char::is_control) {
        return None;
    }
    let words: Vec<_> = text
        .trim()
        .trim_end_matches('?')
        .split_whitespace()
        .collect();
    let (op, path) = match words.as_slice() {
        [a, b, c, d] if a.eq_ignore_ascii_case("count") && *c == "in" => (*b, *d),
        [a, "many", b, "in", d] | [a, "many", b, "are", "in", d]
            if a.eq_ignore_ascii_case("how") =>
        {
            (*b, *d)
        }
        [a, "count", "for", d] => (*a, *d),
        _ => return None,
    };
    if !valid(path) {
        return None;
    }
    let op = match op {
        "lines" | "line" => Count::Lines,
        "bytes" | "byte" => Count::Bytes,
        "words" | "word" => Count::Words,
        _ => return None,
    };
    Some(Step {
        op,
        path: path.to_owned(),
    })
}

/// Verify the data dependency between the utterance and each observed operation.
/// # Errors
/// Rejects partial traces, unrelated inputs and wrong results.
pub fn verify(root: &Path, text: &str, steps: &[Step], answer: &str) -> Result<Step> {
    let expected = parse(text).ok_or(Error::Invalid("unrecognized request"))?;
    require(
        steps == std::slice::from_ref(&expected),
        "request and observed operation disagree",
    )?;
    let data = project_text(root, &expected.path)?;
    let n = expected.op.check(&data);
    require(
        n == expected.op.apply(&data) && answer.trim() == n.to_string(),
        "verification failed",
    )?;
    Ok(expected)
}

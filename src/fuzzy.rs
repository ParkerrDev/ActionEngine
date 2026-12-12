//! Telling that two wordings are one thing: a title with a slip in it
//! ("seinfield"), a name with a word more than it has ("silicon valley
//! hbo"). Used to take a value that worked before, or one a list holds, for
//! what was typed now.

/// The most letters of a wording that are compared.
const MAX_LEN: usize = 96;

/// A wording in the form it is compared in: small letters and digits, its
/// words joined by single spaces.
#[must_use]
pub fn plain(text: &str) -> String {
    let lower: String = text
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else if matches!(c, '\'' | '\u{2019}') {
                '\0'
            } else {
                ' '
            }
        })
        .filter(|c| *c != '\0')
        .collect();
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many slips two wordings are apart: a letter dropped, added or
/// changed, or two neighbours swapped, each one slip.
#[must_use]
pub fn slips(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().take(MAX_LEN).collect();
    let b: Vec<char> = b.chars().take(MAX_LEN).collect();
    let width = b.len().saturating_add(1);
    // Three rows of the table: two back, one back, and the one being made.
    let mut before: Vec<usize> = vec![0; width];
    let mut last: Vec<usize> = (0..width).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut row: Vec<usize> = Vec::with_capacity(width);
        row.push(i.saturating_add(1));
        for (j, cb) in b.iter().enumerate() {
            let at = |r: &[usize], k: usize| r.get(k).copied().unwrap_or(usize::MAX);
            let cost = usize::from(ca != cb);
            let mut best = at(&last, j)
                .saturating_add(cost)
                .min(at(&last, j.saturating_add(1)).saturating_add(1))
                .min(at(&row, j).saturating_add(1));
            let swapped = i > 0
                && j > 0
                && a.get(i.saturating_sub(1)) == Some(cb)
                && b.get(j.saturating_sub(1)) == Some(ca);
            if swapped {
                best = best.min(at(&before, j.saturating_sub(1)).saturating_add(1));
            }
            row.push(best);
        }
        before = last;
        last = row;
    }
    last.last().copied().unwrap_or(0)
}

/// How many slips a wording of this length may have and still be itself.
const fn allowed(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=7 => 1,
        8..=13 => 2,
        _ => 3,
    }
}

/// How far what was said is from a known wording, when it can be taken
/// for it: 0 for the same words, the slips between them when those are
/// few for its length, and otherwise, when every word of the known
/// wording is said in order with at most two words more, 4 and a word
/// more for each. `None` when it is something else.
#[must_use]
pub fn apart(said: &str, known: &str) -> Option<usize> {
    let (said, known) = (plain(said), plain(known));
    if said.is_empty() || known.is_empty() {
        return None;
    }
    if said == known {
        return Some(0);
    }
    let d = slips(&said, &known);
    if d <= allowed(known.chars().count()) {
        return Some(d);
    }
    let want: Vec<&str> = known.split(' ').collect();
    let have: Vec<&str> = said.split(' ').collect();
    let extra = have.len().checked_sub(want.len())?;
    if extra == 0 || extra > 2 {
        return None;
    }
    let mut next = 0usize;
    for word in &have {
        let fits = want
            .get(next)
            .is_some_and(|w| slips(word, w) <= allowed(w.chars().count()));
        if fits {
            next = next.saturating_add(1);
        }
    }
    (next == want.len()).then(|| extra.saturating_add(4))
}

/// The one known wording what was said can be taken for: the nearest, when
/// no other is as near.
#[must_use]
pub fn nearest<'a>(said: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(usize, &str)> = None;
    let mut tied = false;
    for k in known {
        let Some(d) = apart(said, k) else { continue };
        match best {
            Some((b, held)) if d == b && plain(held) != plain(k) => tied = true,
            Some((b, _)) if d >= b => {}
            _ => {
                best = Some((d, k));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, k)| k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slips_are_counted() {
        assert_eq!(slips("seinfeld", "seinfeld"), 0);
        assert_eq!(slips("seinfield", "seinfeld"), 1);
        assert_eq!(slips("sienfield", "seinfeld"), 2);
        assert_eq!(slips("paly", "play"), 1);
        assert_eq!(slips("sillycon valley", "silicon valley"), 2);
        assert_eq!(slips("", "abc"), 3);
    }

    #[test]
    fn a_title_with_slips_or_a_word_more_is_still_the_title() {
        assert_eq!(apart("Silicon Valley", "silicon valley"), Some(0));
        assert_eq!(apart("silicon valey", "Silicon Valley"), Some(1));
        assert_eq!(apart("sillycon valley", "Silicon Valley"), Some(2));
        assert_eq!(apart("seinfield", "Seinfeld"), Some(1));
        assert_eq!(apart("silicon valley hbo", "Silicon Valley"), Some(5));
        assert_eq!(apart("the wire", "The Office"), None);
        assert_eq!(apart("her", "hey"), None);
        assert_eq!(apart("mr robot", "Silicon Valley"), None);
    }

    #[test]
    fn the_nearest_is_taken_unless_two_are_as_near() {
        let known = ["Silicon Valley", "Seinfeld", "Mr. Robot"];
        let pick = |said: &str| nearest(said, known.iter().copied());
        assert_eq!(pick("sienfield"), Some("Seinfeld"));
        assert_eq!(pick("mr robot"), Some("Mr. Robot"));
        assert_eq!(pick("silicon valley hbo"), Some("Silicon Valley"));
        assert_eq!(pick("the sopranos"), None);
        let twins = ["Dune 2021", "Dune 2022"];
        assert_eq!(nearest("dune 2020", twins.iter().copied()), None);
    }
}

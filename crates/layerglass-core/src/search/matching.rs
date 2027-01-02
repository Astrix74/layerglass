//! Measures how well a word matches a piece of text. Checks matches in order of preference,
//! starting with an exact match, then a prefix, a word prefix, a substring, word initials, one or
//! two typos, and finally all letters in order. Scoring compares each search term against each text
//! field of a result.
//!
//! Comparisons and edit distances use characters. [`fold`] defines which widths and cases are
//! equivalent. Before returning results, [`utf16_hits`] converts positions to UTF-16 offsets so the
//! window can highlight the right ranges even when the original text contains characters outside
//! the BMP.

use std::collections::HashSet;

/// How much higher the code points of full-width ASCII characters (U+FF01 to U+FF5E) are than those
/// of their half-width equivalents.
const FULL_WIDTH_OFFSET: u32 = 0xFEE0;

/// Produces a lowercase comparison form with full-width letters, digits, and spaces converted to
/// half width. Each character maps to exactly one character, so positions still match the original
/// text. Both item scoring (`rank.rs`) and file searches (`scan/search.rs`) use this form, so
/// full-width letters typed with a Chinese input method match half-width text in both.
pub fn normalized(text: &str) -> String {
    text.chars().map(fold).collect()
}

/// Returns the comparison form of a character. Preserves characters such as Turkish İ that expand
/// to multiple characters when lowercased so positions don't shift.
pub fn fold(c: char) -> char {
    let plain = match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - FULL_WIDTH_OFFSET).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    };
    let mut lower = plain.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => plain,
    }
}

use crate::model::Hit;

/// A match with a score from 0 to 1 and half-open character ranges `[start, end)` that include the
/// start and exclude the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// The match score. A score of 1 means the entire text matches.
    pub score: f64,
    /// The matching ranges.
    pub hits: Vec<(usize, usize)>,
}

/// Score for an exact match.
const WHOLE: f64 = 1.0;
/// Score for a match at the start of the text.
const AT_START: f64 = 0.9;
/// Score for a match at the start of a word.
const AT_WORD_START: f64 = 0.8;
/// Score for a match on word initials.
const INITIALS: f64 = 0.7;
/// Score for a match inside the text.
const INSIDE: f64 = 0.62;
/// Score for a match with one or two typos.
const TYPO: f64 = 0.45;
/// Base score when all letters appear in order. Consecutive letters and letters at word starts
/// increase the score.
const IN_ORDER: f64 = 0.25;
/// The maximum bonus for letters appearing in order.
const IN_ORDER_RANGE: f64 = 0.3;
/// An ordered match must exceed this fraction of the best possible score.
const IN_ORDER_MIN: f64 = 0.3;
/// Bonus for a letter immediately following the previous one.
const RUN_BONUS: f64 = 2.0;
/// Bonus for a letter at the start of a word.
const WORD_START_BONUS: f64 = 1.5;
/// The maximum score per letter is 1 plus both bonuses.
const BEST_PER_LETTER: f64 = 4.5;
/// For letters in order, the span from first to last can't exceed this multiple of the word length
/// plus [`SPREAD_EXTRA`]. Wider matches are too scattered to be meaningful.
const SPREAD_PER_LETTER: usize = 4;
/// See [`SPREAD_PER_LETTER`].
const SPREAD_EXTRA: usize = 6;
/// Minimum query length for one edit in typo matching.
const ONE_TYPO_FROM: usize = 4;
/// Minimum word length for allowing two typos.
const TWO_TYPOS_FROM: usize = 8;
/// Words in the text shorter than this are skipped when checking for typos.
const TYPO_WORD_MIN: usize = 3;
/// Matching initials, typos, or letters in order requires a printable ASCII term at least this
/// long.
const LOOSE_QUERY_MIN: usize = 2;
/// Common punctuation and path characters that separate words in addition to whitespace.
const SEPARATORS: &str = "-_./:@\\|()[]{}\"'`,;=›*#$~<>!?";

/// Defines whitespace for search input. The byte order mark U+FEFF counts, and U+0085 doesn't.
/// Rust's `char::is_whitespace` does the opposite. Both word splitting and line trimming use this
/// rule.
pub fn is_space(c: char) -> bool {
    c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{85}')
}

/// Checks whether a character separates words by testing for whitespace or membership in
/// [`SEPARATORS`].
fn is_separator(c: char) -> bool {
    is_space(c) || SEPARATORS.contains(c)
}

/// Checks that the text is nonempty and contains only printable ASCII characters from space through
/// `~`.
fn is_printable_ascii(text: &[char]) -> bool {
    !text.is_empty() && text.iter().all(|c| (' '..='~').contains(c))
}

/// Character interval between cancellation checks within a pass over a long field.
const CANCELLATION_INTERVAL: usize = 1024;

/// Checks whether the query has gone stale at the start of each new block of characters.
fn stopped(index: usize, cancelled: &impl Fn() -> bool) -> bool {
    index.is_multiple_of(CANCELLATION_INTERVAL) && cancelled()
}

/// Returns the character indices of word starts, including the first character, the first character
/// after a separator, and uppercase letters in camelCase. `raw` preserves the original case.
fn word_starts(raw: &[char], cancelled: &impl Fn() -> bool) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, pair) in raw.windows(2).enumerate() {
        if stopped(i, cancelled) {
            break;
        }
        let [before, here] = [pair[0], pair[1]];
        let after_separator = is_separator(before) && !is_separator(here);
        let camel_case = before.is_ascii_lowercase() && here.is_ascii_uppercase();
        if after_separator || camel_case {
            starts.push(i + 1);
        }
    }
    starts
}

/// Finds the first occurrence of `needle` in `hay` starting at character index `from`.
fn find(
    hay: &[char],
    needle: &[char],
    from: usize,
    cancelled: &impl Fn() -> bool,
) -> Option<usize> {
    let last = hay.len().checked_sub(needle.len())?;
    (from..=last)
        .take_while(|&i| !stopped(i, cancelled))
        .find(|&i| hay[i..i + needle.len()] == *needle)
}

/// Computes the edit distance between two words. Each insertion, deletion, substitution, or swap of
/// adjacent letters counts as one edit. Returns `max + 1` as soon as the distance clearly exceeds
/// `max`.
fn edits_until(a: &[char], b: &[char], max: usize, cancelled: &impl Fn() -> bool) -> usize {
    let outside = max + 1;
    if a.len().abs_diff(b.len()) > max {
        return outside;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut before_previous = vec![outside; previous.len()];
    let mut current = vec![outside; previous.len()];
    for i in 1..=a.len() {
        if stopped(i, cancelled) {
            return outside;
        }
        // The difference in prefix lengths is a lower bound on the number of insertions or
        // deletions. Compare only prefixes whose lengths differ by at most `max`.
        let first = i.saturating_sub(max).max(1);
        let last = (i + max).min(b.len());
        // Reuse three rows. Mark adjacent cells outside the band as over the limit so stale
        // distances in reused memory can't affect this comparison.
        current[first - 1] = if first == 1 { i } else { outside };
        if last < b.len() {
            current[last + 1] = outside;
        }
        let mut lowest = current[first - 1];
        for j in first..=last {
            let substitute = previous[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut value = (previous[j] + 1).min(current[j - 1] + 1).min(substitute);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(before_previous[j - 2] + 1);
            }
            current[j] = value;
            lowest = lowest.min(value);
        }
        if lowest > max {
            return outside;
        }
        (before_previous, previous, current) = (previous, current, before_previous);
    }
    previous[b.len()].min(outside)
}

/// Allows matches with one or two typos. Also compares long search terms with the start of each
/// word in the text so "playwrite" can find playwright.
fn typo_match(
    query: &[char],
    text: &[char],
    loose: bool,
    cancelled: &impl Fn() -> bool,
) -> Option<Match> {
    if query.len() < ONE_TYPO_FROM {
        return None;
    }
    let max = if query.len() >= TWO_TYPOS_FROM { 2 } else { 1 };
    // In loose mode, compare the whole name when the query contains a separator so ego-browzer can
    // match ego-browser. Keep searching long paths and descriptions word by word.
    if loose
        && query.iter().copied().any(is_separator)
        && edits_until(query, text, max, cancelled) <= max
    {
        return Some(Match {
            score: TYPO,
            hits: vec![(0, text.len())],
        });
    }
    let mut at = 0;
    for word in text.split(|c| is_separator(*c)) {
        if cancelled() {
            return None;
        }
        let close = word.len() >= TYPO_WORD_MIN
            && (edits_until(query, word, max, cancelled) <= max
                || (query.len() >= TWO_TYPOS_FROM
                    && word.len() > query.len()
                    && edits_until(query, &word[..query.len()], max, cancelled) <= max));
        if close {
            return Some(Match {
                score: TYPO,
                hits: vec![(at, at + word.len())],
            });
        }
        // The next word starts after the separator.
        at += word.len() + 1;
    }
    None
}

/// Matches letters that all occur in order. Consecutive letters and letters at word starts earn
/// higher scores. Rejects matches that are too spread out or score too low.
fn letters_in_order(
    query: &[char],
    text: &[char],
    starts: &HashSet<usize>,
    cancelled: &impl Fn() -> bool,
) -> Option<Match> {
    let mut from = 0;
    let mut previous: Option<usize> = None;
    let mut score = 0.0;
    let mut hits: Vec<(usize, usize)> = Vec::new();
    for &letter in query {
        let at = (from..text.len())
            .take_while(|&i| !stopped(i, cancelled))
            .find(|&i| text[i] == letter)?;
        let run = previous.is_some_and(|p| at == p + 1);
        score += 1.0;
        if run {
            score += RUN_BONUS;
        }
        if starts.contains(&at) {
            score += WORD_START_BONUS;
        }
        // Extend the previous range if this letter immediately follows the last one.
        match hits.last_mut() {
            Some(last) if run => last.1 = at + 1,
            _ => hits.push((at, at + 1)),
        }
        previous = Some(at);
        from = at + 1;
    }
    let first = hits.first()?.0;
    let last = hits.last()?.1;
    let share = score / (query.len() as f64 * BEST_PER_LETTER);
    if share <= IN_ORDER_MIN || last - first > query.len() * SPREAD_PER_LETTER + SPREAD_EXTRA {
        return None;
    }
    Some(Match {
        score: IN_ORDER + IN_ORDER_RANGE * share,
        hits,
    })
}

/// Scores the [`normalized`] term `query` against the original text `raw`. Returns `None` if
/// there's no match. Only `loose` mode considers initials and letters in order because these
/// matches can occur by chance in long paths and descriptions.
pub fn match_until(
    query: &str,
    raw: &str,
    loose: bool,
    cancelled: &impl Fn() -> bool,
) -> Option<Match> {
    let mut original = Vec::new();
    let mut text = Vec::new();
    for (index, c) in raw.chars().enumerate() {
        if stopped(index, cancelled) {
            return None;
        }
        original.push(c);
        text.push(fold(c));
    }
    let query: Vec<char> = query.chars().collect();
    if text.is_empty() || query.is_empty() {
        return None;
    }
    let starts = word_starts(&original, cancelled);
    if cancelled() {
        return None;
    }
    let is_start: HashSet<usize> = starts.iter().copied().collect();
    if let Some(first) = find(&text, &query, 0, cancelled) {
        // When there are several matches, prefer one at a word start. If none starts a word, take
        // the first.
        let mut at = first;
        let mut next = Some(first);
        while let Some(here) = next {
            if cancelled() {
                return None;
            }
            if is_start.contains(&here) {
                at = here;
                break;
            }
            next = find(&text, &query, here + 1, cancelled);
        }
        let score = if query.len() == text.len() {
            WHOLE
        } else if at == 0 {
            AT_START
        } else if is_start.contains(&at) {
            AT_WORD_START
        } else {
            INSIDE
        };
        return Some(Match {
            score,
            hits: vec![(at, at + query.len())],
        });
    }
    if !is_printable_ascii(&query) || query.len() < LOOSE_QUERY_MIN {
        return None;
    }
    if loose {
        // Initials let "gp" find general-purpose and "cm" find CLAUDE.md.
        let mut next = 0;
        let mut initials = Vec::new();
        for (offset, &i) in starts.iter().enumerate() {
            if stopped(offset, cancelled) {
                return None;
            }
            if next < query.len() && text[i] == query[next] {
                initials.push((i, i + 1));
                next += 1;
            }
        }
        if next == query.len() {
            return Some(Match {
                score: INITIALS,
                hits: initials,
            });
        }
    }
    // Check typos first. A near match is more informative than scattered letters.
    typo_match(&query, &text, loose, cancelled).or_else(|| {
        loose
            .then(|| letters_in_order(&query, &text, &is_start, cancelled))
            .flatten()
    })
}

/// Converts character offsets in `text` to UTF-16 offsets. Drops positions outside the text.
pub fn utf16_hits(text: &str, hits: &[(usize, usize)]) -> Vec<Hit> {
    // Count the UTF-16 units before character i. The last entry holds the total length.
    let mut before: Vec<u32> = vec![0];
    let mut units = 0u32;
    for c in text.chars() {
        units += if c.len_utf16() == 1 { 1 } else { 2 };
        before.push(units);
    }
    hits.iter()
        .filter_map(|&(start, end)| {
            Some(Hit {
                start: *before.get(start)?,
                end: *before.get(end)?,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/unit/search/matching.rs"]
mod tests;

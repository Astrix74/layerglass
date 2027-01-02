//! Session text can be long, so the list shows only the beginning. This module takes short excerpts
//! and counts lines added and deleted in a diff.

use std::borrow::Cow;

use crate::redact;

/// Bytes kept in memory for a message or command.
pub(crate) const KEPT: usize = 2_048;

/// Keeps the beginning of the text for the list. The list masks what it shows, but text that gets
/// shortened here is already masked because the rest won't be there.
pub(crate) fn keep(text: &str) -> Box<str> {
    let text = text.trim();
    if text.len() <= KEPT {
        return text.into();
    }
    start(&masked(text, KEPT), KEPT).0.trim_end().into()
}

/// Treats runs longer than this as code or data compressed onto one line, rather than as
/// credentials. A value that goes on for longer after a cut counts as data too.
const RUN: usize = 16 * 1024;

/// Room for the quote that closes the longest value. It can have several escapes in front of it.
const QUOTE: usize = 16;

/// Masks the text and keeps what its first `limit` bytes become. The text after the cut can show
/// that a value before it is a secret, as the closing quote of a password does, so masking comes
/// first.
pub(crate) fn masked(text: &str, limit: usize) -> String {
    let (head, cut) = start(text, limit);
    if !cut {
        return redact::mask(text);
    }
    let kept = whole_values(head, &text[head.len()..]);
    let (read, _) = start(text, head.len() + RUN + QUOTE);
    let mut shown = redact::mask_start(read, kept.len());
    if kept.len() < head.len() {
        shown.push('…');
    }
    shown
}

/// Drops the entire run if non-whitespace ASCII characters flank the cut between `head` and `rest`.
/// For minified content, backs up to the last quote to drop the partial value and show the
/// preceding text as usual.
fn whole_values<'a>(head: &'a str, rest: &str) -> &'a str {
    let token = |c: char| c.is_ascii() && !c.is_ascii_whitespace();
    if !head.ends_with(token) || !rest.starts_with(token) {
        return head;
    }
    let prefix = head.trim_end_matches(token);
    let run = &head[prefix.len()..];
    let after = rest.find(|c| !token(c)).unwrap_or(rest.len());
    let quote = run.rfind(['"', '\'', '`']);
    let kept = quote.filter(|_| run.len() + after > RUN);
    kept.map_or(prefix.trim_end(), |at| &head[..=prefix.len() + at])
}

/// Returns up to `limit` bytes from the start of `text` without splitting a character. The second
/// value indicates whether more text follows.
pub(crate) fn start(text: &str, limit: usize) -> (&str, bool) {
    if text.len() <= limit {
        return (text, false);
    }
    (&text[..text.floor_char_boundary(limit)], true)
}

/// Takes the first paragraph for the title, stripping Markdown heading marks. A blank line
/// separates it from any following lists or code.
pub(crate) fn paragraph(text: &str) -> &str {
    let text = text.trim_start();
    let words = text.trim_start_matches('#');
    let text = if words.starts_with(' ') {
        words.trim_start()
    } else {
        text
    };
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        if line.trim().is_empty() {
            break;
        }
        end += line.len();
    }
    &text[..end]
}

/// Skips headings and takes the first body paragraph as the gist of a reply. If it ends in a colon,
/// includes the next paragraph or heading because it contains the details. Uses the first heading
/// if there are only headings.
pub(crate) fn gist(text: &str) -> Cow<'_, str> {
    let mut heading = None;
    let mut rest = text.trim_start();
    while let Some(after) = rest.strip_prefix('#') {
        let title = after.trim_start_matches('#');
        if !title.starts_with(' ') {
            break;
        }
        let (title, body) = title.split_once('\n').unwrap_or((title, ""));
        heading.get_or_insert(title.trim());
        rest = body.trim_start();
    }
    let first = paragraph(rest);
    if first.is_empty() {
        return heading.unwrap_or_default().into();
    }
    let details = paragraph(&rest[first.len()..]);
    if details.is_empty() || !first.trim_end().ends_with([':', '：']) {
        return first.into();
    }
    format!("{first}\n{details}").into()
}

/// Collapses whitespace and keeps up to `limit` characters, plus an ellipsis if shortened.
pub(crate) fn line(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let gap = usize::from(!out.is_empty());
        let length = word.chars().count();
        if count + gap + length > limit {
            // Split the first word if it won't fit. Otherwise, a long path could leave the line
            // empty.
            let room = limit.saturating_sub(count + gap);
            if out.is_empty() || room > limit / 4 {
                out.extend((gap == 1).then_some(' '));
                out.extend(word.chars().take(room));
            }
            out.push('…');
            return out;
        }
        out.extend((gap == 1).then_some(' '));
        out.push_str(word);
        count += gap + length;
    }
    out
}

/// Reads the old and new line counts from a unified diff hunk. An omitted count means one line on
/// that side.
fn hunk(line: &str) -> Option<(u64, u64)> {
    let mut words = line.strip_prefix("@@ ")?.split_whitespace();
    let count = |range: &str| {
        let (offset, length) = range.split_once(',').unwrap_or((range, "1"));
        offset.parse::<u64>().ok()?;
        length.parse::<u64>().ok()
    };
    let old = count(words.next()?.strip_prefix('-')?)?;
    let new = count(words.next()?.strip_prefix('+')?)?;
    (words.next()? == "@@").then_some((old, new))
}

/// Only --- and +++ outside hunks mark file headers. Content inside a hunk, such as SQL comments,
/// can start with the same characters.
pub(crate) fn changed_lines<'a>(diff: impl IntoIterator<Item = &'a str>) -> (u32, u32) {
    let (mut added, mut removed) = (0, 0);
    let (mut old, mut new) = (0u64, 0u64);
    for line in diff {
        let inside = old != 0 || new != 0;
        match line.as_bytes().first() {
            Some(b'@') => (old, new) = hunk(line).unwrap_or_default(),
            Some(b'+') if inside || !line.starts_with("+++ ") => {
                added += 1;
                new = new.saturating_sub(1);
            }
            Some(b'-') if inside || !line.starts_with("--- ") => {
                removed += 1;
                old = old.saturating_sub(1);
            }
            Some(b' ') => {
                old = old.saturating_sub(1);
                new = new.saturating_sub(1);
            }
            _ => {}
        }
    }
    (added, removed)
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/excerpt.rs"]
mod tests;

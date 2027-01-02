//! Session text can be long, so the list shows only the beginning. This module takes short excerpts
//! and counts lines added and deleted in a diff.

use std::borrow::Cow;
use std::ops::Range;

use crate::redact;

/// Bytes kept in memory for a message or command.
pub(crate) const KEPT: usize = 2_048;

/// Keeps the beginning of the text for the list.
pub(crate) fn keep(text: &str) -> Box<str> {
    before_mask(text.trim_start(), KEPT).trim_end().into()
}

/// Treats runs longer than this as code or data compressed onto one line, rather than as
/// credentials.
const RUN: usize = 16 * 1024;

/// The number of bytes on each side of a cut that can show whether a value near it is a secret.
const AROUND: usize = 2 * 1024;

/// Shortens text that will be masked. A value that masking the full text hides stays hidden, even if
/// the cut splits it or removes the closing quote that gives it away.
pub(crate) fn before_mask(text: &str, limit: usize) -> Cow<'_, str> {
    let (head, cut) = start(text, limit);
    if !cut {
        return Cow::Borrowed(head);
    }
    let mut kept = whole_values(head, &text[head.len()..]);
    loop {
        let shown = if kept.len() == head.len() {
            Cow::Borrowed(head)
        } else {
            Cow::Owned(format!("{kept}…"))
        };
        match exposed(text, &shown, kept.len()) {
            Some(at) => kept = text[..at].trim_end(),
            None => return shown,
        }
    }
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

/// Finds the first value near the end of an excerpt that is a secret only together with the text
/// after it. `shown` is the excerpt, and its first `length` bytes are the start of `text`.
fn exposed(text: &str, shown: &str, length: usize) -> Option<usize> {
    let from = text.floor_char_boundary(length.saturating_sub(AROUND));
    let near = length - from;
    let (around, _) = start(&text[from..], near + AROUND);
    let mut secrets = redact::find(around);
    secrets.retain(|secret| secret.start < near);
    if secrets.is_empty() {
        return None;
    }
    let masked = redact::find(&shown[from..]);
    let covers = |mask: &Range<usize>, secret: &Range<usize>| {
        mask.start <= secret.start && secret.end.min(near) <= mask.end
    };
    secrets
        .iter()
        .find(|secret| !masked.iter().any(|mask| covers(mask, secret)))
        .map(|secret| from + secret.start)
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
/// includes the next paragraph because it contains the details. Uses the first heading if there are
/// only headings.
pub(crate) fn gist(text: &str) -> &str {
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
        return heading.unwrap_or_default();
    }
    if !first.trim_end().ends_with([':', '：']) {
        return first;
    }
    let after = &rest[first.len()..];
    let blank = after.len() - after.trim_start().len();
    &rest[..first.len() + blank + paragraph(after).len()]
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

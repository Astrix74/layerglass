//! Handles bold, italics, link destinations, bare URLs, and HTML comments within a line of
//! Markdown. `markdown/mod.rs` handles whole-line constructs such as front matter, fences,
//! headings, and thematic breaks and passes the remaining lines here. Inline code stays uncolored,
//! and asterisks and links inside it are ignored.

use std::ops::Range;

use super::push;
use crate::format::highlight::Span;
use crate::format::markdown::{LINK, code_spans};
use crate::model::TokenKind;

/// Prefixes that identify bare URLs to highlight in the text.
const URL_SCHEMES: [&str; 2] = ["https://", "http://"];

/// These trailing punctuation marks usually belong to the sentence, so the lexer excludes them from
/// the URL.
const URL_TRAILING: &[u8] = b".,:;!?*_~";

/// An emphasis marker awaiting a match.
#[derive(Clone, Copy)]
struct Opener {
    /// The byte offset of the marker within the line.
    at: usize,
    /// The marker character, either `*` or `_`.
    mark: u8,
    /// One marker means italics. Two or more mean bold.
    kind: TokenKind,
    /// The number of spans in `out` when the marker appeared. Spans added afterward fall inside
    /// this emphasis.
    first: usize,
}

/// Reads inline Markdown starting at byte `from` of the line. `base` is the line's position in the
/// full text. Leaves inline code uncolored and ignores asterisks and links inside it. Highlights
/// only the destination of a link. If an HTML comment starting with `<!--` doesn't close on this
/// line, `comment` records that it continues on the next.
pub(super) fn inline(
    line: &str,
    base: usize,
    from: usize,
    out: &mut Vec<Span>,
    comment: &mut bool,
) {
    let b = line.as_bytes();
    let codes = code_spans(line);
    let targets = link_targets(line, &codes);
    // Track one unmatched `*`, `_`, `**`, or `__` at a time so emphasis spans don't nest.
    let mut open = None;
    // Track the next inline code span and link destination. Both lists are in source order, so a
    // single forward pass covers the line.
    let mut code = 0;
    let mut target = 0;
    let mut i = from;
    while i < b.len() {
        while codes.get(code).is_some_and(|r| r.end <= i) {
            code += 1;
        }
        if let Some(r) = codes.get(code).filter(|r| r.start <= i) {
            i = r.end;
            continue;
        }
        while targets.get(target).is_some_and(|r| r.start < i) {
            target += 1;
        }
        if let Some(r) = targets.get(target).filter(|r| r.start == i) {
            push(out, base + r.start, base + r.end, TokenKind::Link);
            i = r.end;
            continue;
        }
        i = match b[i] {
            // Display backslash-escaped punctuation literally, as in `\*`.
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i + 2,
            b'<' if line[i..].starts_with("<!--") => match line[i + 4..].find("-->") {
                Some(p) => {
                    let end = i + 4 + p + 3;
                    push(out, base + i, base + end, TokenKind::Comment);
                    end
                }
                None => {
                    push(out, base + i, base + b.len(), TokenKind::Comment);
                    *comment = true;
                    b.len()
                }
            },
            b'<' => match autolink_end(b, i) {
                // Exclude the angle brackets from the address.
                Some(end) => {
                    push(out, base + i + 1, base + end - 1, TokenKind::Link);
                    end
                }
                None => i + 1,
            },
            b'h' | b'H' if url_starts(line, i) => {
                let end = url_end(line, i);
                push(out, base + i, base + end, TokenKind::Link);
                end
            }
            b'*' | b'_' => delimiter(line, i, base, out, &mut open),
            _ => i + 1,
        };
    }
}

/// Returns link destinations in source order for one line. Skips links that start inside inline
/// code.
fn link_targets(line: &str, codes: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut code = 0;
    for caps in LINK.captures_iter(line) {
        // Group 0 is the entire link. Group 3 is the destination.
        let (Some(whole), Some(target)) = (caps.get(0), caps.get(3)) else {
            continue;
        };
        while codes.get(code).is_some_and(|r| r.end <= whole.start()) {
            code += 1;
        }
        if codes.get(code).is_some_and(|r| r.start <= whole.start()) {
            continue;
        }
        out.push(target.range());
    }
    out
}

/// Reads a run of `*` or `_` starting at `at`. Adjacent characters determine whether it can open or
/// close emphasis. This simplifies the left- and right-flanking delimiter rules in CommonMark
/// section 6.2 by omitting punctuation distinctions. Highlights the open span if this run can close
/// it. Returns the position after the run.
fn delimiter(
    line: &str,
    at: usize,
    base: usize,
    out: &mut Vec<Span>,
    open: &mut Option<Opener>,
) -> usize {
    let b = line.as_bytes();
    let mark = b[at];
    let mut end = at;
    while b.get(end) == Some(&mark) {
        end += 1;
    }
    let before = line[..at].chars().next_back();
    let after = line[end..].chars().next();
    // Opening emphasis requires a nonspace character immediately after the marker. Closing it
    // requires one immediately before.
    let mut opens = after.is_some_and(|c| !c.is_whitespace());
    let mut closes = before.is_some_and(|c| !c.is_whitespace());
    if mark == b'_' {
        // Ignore underscores inside words so `snake_case` appears as written.
        opens &= !before.is_some_and(char::is_alphanumeric);
        closes &= !after.is_some_and(char::is_alphanumeric);
    }
    let kind = if end - at >= 2 {
        TokenKind::Strong
    } else {
        TokenKind::Emphasis
    };
    match *open {
        Some(o) if closes && o.mark == mark && o.kind == kind => {
            wrap(out, o.first, base + o.at, base + end, kind);
            *open = None;
        }
        None if opens => {
            *open = Some(Opener {
                at,
                mark,
                kind,
                first: out.len(),
            });
        }
        _ => {}
    }
    end
}

/// Highlights emphasis over `start..end`. Previously highlighted spans inside it, such as links in
/// bold text, are in `out[first..]` and keep their own colors. Emphasis fills only the gaps so
/// spans don't overlap.
fn wrap(out: &mut Vec<Span>, first: usize, start: usize, end: usize, kind: TokenKind) {
    let inner = out.split_off(first);
    let mut at = start;
    for span in inner {
        push(out, at, span.start, kind);
        at = at.max(span.end);
        out.push(span);
    }
    push(out, at, end, kind);
}

/// Finds the end of a URI autolink such as `<https://example.com>` (CommonMark section 6.5). The
/// scheme starts with an ASCII letter and allows ASCII letters, digits, `+`, `.`, and `-`. Rejects
/// spaces, tabs, and `<` between the colon and `>`. Returns `None` if the scan fails.
fn autolink_end(b: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    if !b.get(i).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    while b
        .get(i)
        .is_some_and(|&c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
    {
        i += 1;
    }
    if b.get(i) != Some(&b':') {
        return None;
    }
    while let Some(&c) = b.get(i) {
        match c {
            b'>' => return Some(i + 1),
            b'<' | b' ' | b'\t' => return None,
            _ => i += 1,
        }
    }
    None
}

/// Checks whether a bare URL starts at `at`. Requires a case-insensitive `http://` or `https://`
/// prefix with no letter or digit immediately before it.
fn url_starts(line: &str, at: usize) -> bool {
    let rest = &line[at..];
    let scheme = URL_SCHEMES.iter().any(|s| {
        rest.get(..s.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(s))
    });
    scheme
        && !line[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
}

/// Finds the end of a bare URL. Stops at whitespace, angle brackets, quotes, backticks, square
/// brackets, or Chinese punctuation. Strips trailing periods, commas, similar punctuation, and
/// unmatched `)` characters because they usually belong to the surrounding sentence, as in `(see
/// https://a.com/x).`.
fn url_end(line: &str, at: usize) -> usize {
    let stop = line[at..]
        .char_indices()
        .find(|&(_, c)| {
            c.is_whitespace()
                || matches!(c, '<' | '>' | '"' | '\'' | '`' | '[' | ']')
                || (!c.is_ascii() && !c.is_alphanumeric())
        })
        .map_or(line.len(), |(n, _)| at + n);
    let b = line.as_bytes();
    let url = &b[at..stop];
    // Parentheses in the URL should balance. Extra closing parentheses belong to the surrounding
    // text.
    let opens = url.iter().filter(|&&c| c == b'(').count();
    let mut extra = url
        .iter()
        .filter(|&&c| c == b')')
        .count()
        .saturating_sub(opens);
    let mut end = stop;
    while end > at {
        let last = b[end - 1];
        if URL_TRAILING.contains(&last) {
            end -= 1;
        } else if last == b')' && extra > 0 {
            extra -= 1;
            end -= 1;
        } else {
            break;
        }
    }
    end
}

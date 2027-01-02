//! Tokenizes Markdown using CommonMark 0.31.2 (<https://spec.commonmark.org/0.31.2/>) and GFM's
//! extended autolinks (<https://github.github.com/gfm/#autolinks-extension->). Highlights ATX
//! headings, bold, italics, link destinations, URLs, HTML comments, and thematic breaks. Fenced
//! code blocks and inline code stay uncolored. Asterisks and links inside them are ignored.
//!
//! The YAML lexer handles front matter opened by `---` and closed by `---` or `...`. Both
//! delimiters use the comment color. Front matter, fences, inline code, headings, and links use the
//! same rules as `format::markdown` so highlighting and file annotations agree.

/// Inline Markdown on one line, including bold, italics, link destinations, URLs, and HTML
/// comments.
mod inline;

use super::{Span, yaml};
use crate::format::markdown::{HEADING, fence_line, header_range};
use crate::model::TokenKind;
use inline::inline;

/// The minimum number of `-`, `*`, or `_` characters in a thematic break (CommonMark section 4.1).
const MIN_RULE: usize = 3;

/// Returns Markdown highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    // The line number of the closing front matter delimiter, starting at 0.
    let header_end = header_range(text).map(|range| {
        text[..range.end]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count()
    });
    // The currently open fenced code block.
    let mut fence = None;
    // Whether we're inside a multiline HTML comment.
    let mut comment = false;
    let mut next = 0;
    for (n, line) in text.split('\n').enumerate() {
        let base = next;
        next += line.len() + 1;
        if let Some(end) = header_end
            && n <= end
        {
            if n == end {
                // Convert YAML offsets between the front matter delimiters to full-text positions.
                let body = text.find('\n').map_or(text.len(), |p| p + 1);
                out.extend(yaml::spans(&text[body..base]).into_iter().map(|s| Span {
                    start: s.start + body,
                    end: s.end + body,
                    kind: s.kind,
                }));
            }
            if n == 0 || n == end {
                push(
                    &mut out,
                    base,
                    base + line.trim_end().len(),
                    TokenKind::Comment,
                );
            }
            continue;
        }
        if comment {
            // A multiline HTML comment ends at `-->`. Body text can follow on the same line.
            match line.find("-->") {
                Some(p) => {
                    push(&mut out, base, base + p + 3, TokenKind::Comment);
                    comment = false;
                    inline(line, base, p + 3, &mut out, &mut comment);
                }
                None => push(&mut out, base, base + line.len(), TokenKind::Comment),
            }
            continue;
        }
        // Leave both the fence lines and the code block contents uncolored.
        if fence_line(line, &mut fence) || fence.is_some() {
            continue;
        }
        let content = line.trim_end();
        let indent = content.len() - content.trim_start().len();
        if is_rule(content) {
            push(
                &mut out,
                base + indent,
                base + content.len(),
                TokenKind::Comment,
            );
        } else if HEADING.is_match(line) {
            // Use one color for the entire heading, including any bold text and links.
            push(
                &mut out,
                base + indent,
                base + content.len(),
                TokenKind::Heading,
            );
        } else {
            inline(line, base, 0, &mut out, &mut comment);
        }
    }
    out
}

/// Checks whether the line is a thematic break with at least three identical `-`, `*`, or `_`
/// characters, optionally separated by spaces (CommonMark section 4.1).
fn is_rule(line: &str) -> bool {
    let mut mark = None;
    let mut count = 0;
    for c in line.chars() {
        match c {
            ' ' | '\t' => {}
            '-' | '*' | '_' if mark.is_none_or(|m| m == c) => {
                mark = Some(c);
                count += 1;
            }
            _ => return false,
        }
    }
    count >= MIN_RULE
}

/// Records a span unless it's empty.
fn push(out: &mut Vec<Span>, start: usize, end: usize, kind: TokenKind) {
    if start < end {
        out.push(Span { start, end, kind });
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/format/highlight/markdown.rs"]
mod tests;

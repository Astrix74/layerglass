//! Tokenizes shell scripts according to the Bash Reference Manual at
//! <https://www.gnu.org/software/bash/manual/bash.html>. Highlights comments, single- and
//! double-quoted strings, `$'…'` strings, here documents, keywords, and words made up entirely of
//! digits. Leaves variables and commands uncolored.
//!
//! A `#` starts a comment only at the start of a word, so the `#` in `${#arr[@]}`, `$#`, and `a#b`
//! doesn't start one. The body of a here document uses the string color from the line after `<<EOF`
//! through the line containing only `EOF`. This keeps apostrophes in the body from looking like
//! unfinished strings.

use super::literals::string_end;
use super::{Span, line_end};
use crate::model::TokenKind;

/// Words highlighted as keywords include the reserved words in section 3.2.1 of the Bash manual,
/// builtins commonly used for variable declarations and control flow, and `true` and `false`.
const KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "select", "function", "in", "time", "coproc", "export", "local", "return", "readonly",
    "declare", "typeset", "unset", "break", "continue", "exit", "true", "false",
];

/// Returns shell highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    // For each here document opened with `<<` on this line, record its closing marker and whether
    // it uses `<<-`, in order of appearance.
    let mut heredocs: Vec<(&str, bool)> = Vec::new();
    // Track the nesting depth of `((` arithmetic expressions. Inside them, `<<` means a left shift
    // and can't start a here document.
    let mut arithmetic = 0usize;
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let start = i;
        let kind = match c {
            b'\n' => {
                i += 1;
                // The bodies of here documents opened on the previous line start here, one after
                // another.
                for (tag, tabs) in std::mem::take(&mut heredocs) {
                    let end = heredoc_end(text, i, tag, tabs);
                    out.push(Span {
                        start: i,
                        end,
                        kind: TokenKind::String,
                    });
                    // Skip the closing line's newline so the next here document starts on the
                    // following line.
                    i = (end + 1).min(b.len());
                }
                continue;
            }
            b'#' if word_starts(b, i) => {
                i = line_end(b, i);
                TokenKind::Comment
            }
            // Single quotes allow no escapes. `$'…'` strings allow backslash escapes. Both can span
            // lines.
            b'\'' => {
                let escapes = i > 0 && b[i - 1] == b'$';
                i = string_end(b, i + 1, b'\'', escapes, true);
                TokenKind::String
            }
            b'"' => {
                i = string_end(b, i + 1, b'"', true, true);
                TokenKind::String
            }
            // A backslash escapes the next character. At the end of a line, it continues the
            // command on the next line.
            b'\\' => {
                i += 2;
                continue;
            }
            b'<' if b.get(i + 1) == Some(&b'<') => {
                if b.get(i + 2) == Some(&b'<') || arithmetic > 0 {
                    // `<<<` introduces a here string. In arithmetic, `<<` means a left shift.
                    i += if b.get(i + 2) == Some(&b'<') { 3 } else { 2 };
                    continue;
                }
                let Some((tag, tabs, tag_start, tag_end)) = heredoc_tag(text, i + 2) else {
                    i += 2;
                    continue;
                };
                heredocs.push((tag, tabs));
                out.push(Span {
                    start: tag_start,
                    end: tag_end,
                    kind: TokenKind::String,
                });
                i = tag_end;
                continue;
            }
            b'(' | b')' if b.get(i + 1) == Some(&c) => {
                // `((` starts an arithmetic expression and `))` ends it.
                if c == b'(' {
                    arithmetic += 1;
                } else {
                    arithmetic = arithmetic.saturating_sub(1);
                }
                i += 2;
                continue;
            }
            _ if word_byte(c) && word_starts(b, i) => {
                i = word_end(b, i);
                let word = &text[start..i];
                if KEYWORDS.contains(&word) {
                    TokenKind::Keyword
                } else if word.bytes().all(|c| c.is_ascii_digit()) {
                    TokenKind::Number
                } else {
                    continue;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(Span {
            start,
            end: i,
            kind,
        });
    }
    out
}

/// Checks whether a byte can occur in a word. Whitespace, quotes, backticks, `;`, `&`, `|`, `(`,
/// `)`, `<`, and `>` separate words. Everything else belongs to the word, including `$`, `{`, `#`,
/// and non-ASCII characters.
fn word_byte(c: u8) -> bool {
    !c.is_ascii_whitespace()
        && !matches!(
            c,
            b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>' | b'\'' | b'"' | b'`'
        )
}

/// Checks whether `at` starts a word. It must be at the beginning of the text or immediately after
/// whitespace or a delimiter such as `;`, `&`, `|`, `(`, `)`, `<`, or `>`.
fn word_starts(b: &[u8], at: usize) -> bool {
    at == 0
        || b[at - 1].is_ascii_whitespace()
        || matches!(b[at - 1], b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>')
}

/// Finds the end of a word starting at `from`. Backslash-escaped characters belong to the word, so
/// `foo\ bar` counts as one word.
fn word_end(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while let Some(&c) = b.get(i) {
        if c == b'\\' {
            i += 2;
        } else if word_byte(c) {
            i += 1;
        } else {
            break;
        }
    }
    // A trailing backslash takes `i` past the end.
    i.min(b.len())
}

/// Reads the closing marker after `<<`. `from` is the position after `<<`. With `<<-`, the closing
/// line may start with tabs. The marker may use single quotes, double quotes, or a backslash for
/// quoting. The quotes aren't part of the marker. Returns the marker itself, whether it uses `<<-`,
/// and the range to highlight including quotes. Returns `None` if no marker follows `<<`.
fn heredoc_tag(text: &str, from: usize) -> Option<(&str, bool, usize, usize)> {
    let b = text.as_bytes();
    let tabs = b.get(from) == Some(&b'-');
    let mut start = from + usize::from(tabs);
    while matches!(b.get(start), Some(b' ' | b'\t')) {
        start += 1;
    }
    let (tag, end) = match b.get(start) {
        Some(&quote @ (b'\'' | b'"')) => {
            let end = string_end(b, start + 1, quote, false, false);
            // An unclosed quote extends to the end of the line, leaving no closing quote to strip
            // from the marker.
            let inner_end = if b.get(end - 1) == Some(&quote) && end - 1 > start {
                end - 1
            } else {
                end
            };
            (text.get(start + 1..inner_end)?, end)
        }
        Some(b'\\') => {
            let end = word_end(b, start + 1);
            (text.get(start + 1..end)?, end)
        }
        _ => {
            let end = word_end(b, start);
            (text.get(start..end)?, end)
        }
    };
    (!tag.is_empty()).then_some((tag, tabs, start, end))
}

/// Reads a here document body from `from` through the line containing only the closing marker
/// `tag`, including that line. When `tabs` is true (`<<-`), the line may start with tabs. Returns
/// the end of that line or the end of the text if the closing marker is missing.
fn heredoc_end(text: &str, from: usize, tag: &str, tabs: bool) -> usize {
    let mut at = from;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
        let line = &text[at..end];
        let line = if tabs {
            line.trim_start_matches('\t')
        } else {
            line
        };
        if line == tag {
            return end;
        }
        at = end + 1;
    }
    text.len()
}

#[cfg(test)]
#[path = "../../../tests/unit/format/highlight/shell.rs"]
mod tests;

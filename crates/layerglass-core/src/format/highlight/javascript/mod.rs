//! Tokenizes JavaScript and TypeScript. Comments, strings, template literals, numbers, and keywords
//! each have their own color. Property names after `.` and keys in object literals use the key
//! color.
//!
//! The contents of `${…}` in a template literal are ordinary code. The lexer tracks open delimiters
//! and resumes reading the template when a `}` matches `${`. Regular expressions have no color, but
//! the lexer recognizes them so quotes and slashes inside them don't start strings or comments. A
//! `/` after a value such as a name, number, or closing delimiter means division. Otherwise it
//! starts a regular expression.

/// Words highlighted as keywords.
mod keywords;

use super::literals::{number_end, string_end};
use super::{Span, block_comment_end, line_end, word_end};
use crate::model::TokenKind;
use keywords::{KEYWORDS, VALUE_KEYWORDS};

/// The marker for `${` in the stack of open delimiters. Ordinary delimiters use their own
/// characters.
const TEMPLATE: u8 = b'$';

/// The state the lexer tracks during a single pass over the text.
struct Lexer<'a> {
    text: &'a str,
    /// The bytes of the same text.
    b: &'a [u8],
    out: Vec<Span>,
    /// Unclosed `(`, `[`, `{`, and template literal `${` delimiters, innermost last.
    open: Vec<u8>,
    /// Whether the next `/` starts a regular expression.
    regex: bool,
    /// Whether the next name followed by a colon is an object key. This can happen after `{`, a
    /// comma, a semicolon, or a line break inside braces.
    key: bool,
    /// The earliest position to try another regular expression. After a failed attempt, all
    /// remaining slashes on that line count as division. This avoids repeated scans to the end of a
    /// line with many slashes.
    no_regex_before: usize,
}

/// Returns JavaScript and TypeScript highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let mut lexer = Lexer {
        text,
        b: text.as_bytes(),
        out: Vec::new(),
        open: Vec::new(),
        regex: true,
        key: false,
        no_regex_before: 0,
    };
    lexer.run();
    lexer.out
}

impl Lexer<'_> {
    /// Reads the text once from start to finish.
    fn run(&mut self) {
        let b = self.b;
        let mut i = 0;
        // Highlight a leading `#!/usr/bin/env node` as a comment. It's meant for the operating
        // system.
        if b.starts_with(b"#!") {
            i = line_end(b, 0);
            self.push(0, i, TokenKind::Comment);
        }
        while let Some(&c) = b.get(i) {
            let next = b.get(i + 1).copied();
            i = match c {
                b'\n' => {
                    // After a line break inside braces, the next name may be a key in an object or
                    // type.
                    self.key = self.open.last() == Some(&b'{');
                    i + 1
                }
                b' ' | b'\t' => i + 1,
                b'/' if next == Some(b'/') => self.token(i, line_end(b, i), TokenKind::Comment),
                b'/' if next == Some(b'*') => {
                    self.token(i, block_comment_end(b, i + 2), TokenKind::Comment)
                }
                b'/' if self.regex && i >= self.no_regex_before => self.regex_or_divide(i),
                b'\'' | b'"' => {
                    // Ordinary strings can't span lines unless the line ends with a backslash.
                    let end = string_end(b, i + 1, c, true, false);
                    self.value(i, end, Some(TokenKind::String))
                }
                b'`' => self.template(i, i + 1),
                b'0'..=b'9' => self.value(i, number_end(b, i), Some(TokenKind::Number)),
                b'.' if next.is_some_and(|n| n.is_ascii_digit()) => {
                    self.value(i, number_end(b, i), Some(TokenKind::Number))
                }
                c if c.is_ascii_alphabetic() || matches!(c, b'_' | b'$') || !c.is_ascii() => {
                    self.word(i)
                }
                b'{' => self.opens(i, c, true),
                b'(' | b'[' => self.opens(i, c, false),
                b'}' => self.closes_brace(i),
                b')' | b']' => {
                    let pair = if c == b')' { b'(' } else { b'[' };
                    if self.open.last() == Some(&pair) {
                        self.open.pop();
                    }
                    self.value(i, i + 1, None)
                }
                b',' | b';' => {
                    self.regex = true;
                    self.key = self.open.last() == Some(&b'{');
                    i + 1
                }
                // The remaining characters are operators. A `/` after one starts a regular
                // expression.
                _ => {
                    self.regex = true;
                    self.key = false;
                    i + 1
                }
            };
        }
    }

    /// Records a comment or another token that leaves the context unchanged and returns the
    /// position after it.
    fn token(&mut self, start: usize, end: usize, kind: TokenKind) -> usize {
        self.push(start, end, kind);
        end
    }

    /// Records a value such as a string, number, or closing delimiter. Applies no color when `kind`
    /// is `None`. A following `/` means division, and an object key can't immediately follow a
    /// value.
    fn value(&mut self, start: usize, end: usize, kind: Option<TokenKind>) -> usize {
        if let Some(kind) = kind {
            self.push(start, end, kind);
        }
        self.regex = false;
        self.key = false;
        end
    }

    /// Reads a name as a keyword, property name, object key, or ordinary variable name. Returns the
    /// position after the name.
    fn word(&mut self, start: usize) -> usize {
        let b = self.b;
        let end = word_end(b, start);
        let word = &self.text[start..end];
        // A name immediately after `.` is a property, as in `a.b` and `a?.b`. The three dots in
        // `...rest` indicate spread syntax and don't introduce a property.
        let property = start > 0 && b[start - 1] == b'.' && !(start > 1 && b[start - 2] == b'.');
        if property || (self.key && colon_follows(b, end)) {
            return self.value(start, end, Some(TokenKind::Key));
        }
        if KEYWORDS.contains(&word) {
            self.push(start, end, TokenKind::Keyword);
            // The slash in `return /a/` starts a regular expression. The one in `this / 2` means
            // division.
            self.regex = !VALUE_KEYWORDS.contains(&word);
            self.key = false;
            return end;
        }
        self.value(start, end, None)
    }

    /// Records an opening delimiter. An object key may follow `{`.
    fn opens(&mut self, at: usize, c: u8, key: bool) -> usize {
        self.open.push(c);
        self.regex = true;
        self.key = key;
        at + 1
    }

    /// Handles a `}` by closing the nearest `{` or ending `${…}` and resuming the template literal.
    /// Also closes any unmatched `(` and `[` left by syntax errors.
    fn closes_brace(&mut self, at: usize) -> usize {
        while let Some(top) = self.open.pop() {
            if top == TEMPLATE {
                return self.template(at + 1, at + 1);
            }
            if top == b'{' {
                break;
            }
        }
        self.value(at, at + 1, None)
    }

    /// Highlights a template literal segment from `start` and searches for its end from `from`.
    /// `start` is the opening backtick or the position after `${…}`. The segment ends just after
    /// the closing backtick or just before the next `${`. In the latter case, records the open `${`
    /// and resumes reading code. Returns the next position to read.
    fn template(&mut self, start: usize, from: usize) -> usize {
        let b = self.b;
        let mut i = from;
        while let Some(&c) = b.get(i) {
            match c {
                b'\\' => i += 2,
                b'`' => return self.value(start, i + 1, Some(TokenKind::String)),
                b'$' if b.get(i + 1) == Some(&b'{') => {
                    self.push(start, i, TokenKind::String);
                    self.open.push(TEMPLATE);
                    self.regex = true;
                    self.key = false;
                    return i + 2;
                }
                _ => i += 1,
            }
        }
        // An unfinished template literal extends to the end of the text.
        self.value(start, b.len(), Some(TokenKind::String))
    }

    /// Handles a `/` where a regular expression can start. Regular expressions can't span lines. If
    /// the line ends before the expression closes, treats this `/` as division and skips further
    /// attempts to read regular expressions on the line. Leaves regular expressions uncolored.
    fn regex_or_divide(&mut self, at: usize) -> usize {
        match regex_end(self.b, at) {
            Some(end) => self.value(at, end, None),
            None => {
                self.no_regex_before = line_end(self.b, at);
                self.regex = true;
                self.key = false;
                at + 1
            }
        }
    }

    /// Records a span unless it's empty.
    fn push(&mut self, start: usize, end: usize, kind: TokenKind) {
        if start < end {
            self.out.push(Span { start, end, kind });
        }
    }
}

/// Checks whether a colon or the TypeScript optional property marker `?:` follows a name, skipping
/// intervening spaces. `from` is the position after the name.
fn colon_follows(b: &[u8], from: usize) -> bool {
    let mut i = from;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    match b.get(i) {
        Some(b':') => true,
        Some(b'?') => b.get(i + 1) == Some(&b':'),
        _ => false,
    }
}

/// Finds the end of a regular expression starting with `/`, including trailing flag letters. A `/`
/// inside square brackets doesn't end it. A backslash escapes the next character. Returns `None` if
/// the line ends before the expression closes.
fn regex_end(b: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    let mut class = false;
    while let Some(&c) = b.get(i) {
        match c {
            b'\n' => return None,
            b'\\' if b.get(i + 1) == Some(&b'\n') => return None,
            b'\\' => i += 2,
            b'[' => {
                class = true;
                i += 1;
            }
            b']' => {
                class = false;
                i += 1;
            }
            b'/' if !class => {
                i += 1;
                while b.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                return Some(i);
            }
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
#[path = "../../../../tests/unit/format/highlight/javascript.rs"]
mod tests;

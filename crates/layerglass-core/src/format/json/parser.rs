//! Reads JSON using the registered syntax and preserves the byte range of each key and value.
use super::{Error, Json, Member, Node};
use crate::model::Lang;
use crate::model::ParseErrorCode as Code;

/// The maximum nesting depth for arrays and objects. Deeper nesting raises an error to keep
/// recursion from exhausting the stack. Real settings files are only a few levels deep. Tests use
/// this limit too.
pub(super) const MAX_DEPTH: usize = 256;

/// Reads a single JSON value with optional surrounding whitespace and no other trailing content.
/// Returns the full tree on success or the location and cause of the first error on failure.
pub(crate) fn parse(text: &str) -> Result<Node, Error> {
    parse_as(Lang::Json, text)
}

/// Parses the specified language. Strict mode preserves the original error locations and reasons.
pub(crate) fn parse_as(lang: Lang, text: &str) -> Result<Node, Error> {
    if lang != Lang::Json5 && text.starts_with('\u{feff}') {
        return Err(Error {
            at: 0,
            code: Code::ByteOrderMark,
        });
    }
    let mut p = Parser {
        s: text.as_bytes(),
        text,
        i: 0,
        lang,
    };
    p.space()?;
    // Treat a file containing only whitespace as empty.
    if p.i == p.s.len() {
        return Err(p.error(Code::Empty));
    }
    // The whole file is one value starting at depth 0.
    let node = p.value(0)?;
    p.space()?;
    // There's more input after the value.
    if p.i < p.s.len() {
        return Err(p.error(Code::ExtraText));
    }
    Ok(node)
}

/// Tracks the input text and current parse position. The parser reads strings and numbers in
/// scalars.rs.
pub(super) struct Parser<'a> {
    /// The input bytes used to identify characters.
    pub(super) s: &'a [u8],
    /// The same text used to slice out strings and numbers.
    pub(super) text: &'a str,
    /// The offset of the next byte to inspect.
    pub(super) i: usize,
    pub(super) lang: Lang,
}

impl Parser<'_> {
    /// Creates an error at the current position.
    pub(super) fn error(&self, code: Code) -> Error {
        Error { at: self.i, code }
    }

    /// Returns the current byte without advancing, or `None` at the end of the input. `copied`
    /// converts `&u8` to `u8`.
    pub(super) fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    /// Skips whitespace and any comments the syntax allows. An unterminated block comment reports
    /// an error at its start.
    fn space(&mut self) -> Result<(), Error> {
        while let Some(ch) = self.text[self.i..].chars().next() {
            if super::space_char(ch, self.lang) {
                self.i += ch.len_utf8();
            } else if let Some(end) = super::comment_end(self.text, self.i, self.lang) {
                if self.lang == Lang::Json {
                    return Err(self.error(Code::Comment));
                }
                self.i = end?;
            } else {
                break;
            }
        }
        Ok(())
    }

    /// Reads a value at the current position, using the first byte to determine its kind. `depth`
    /// is the current nesting depth. The returned node records where the value starts and ends.
    fn value(&mut self, depth: usize) -> Result<Node, Error> {
        if depth > MAX_DEPTH {
            return Err(self.error(Code::TooDeep));
        }
        let start = self.i;
        let value = match self.peek() {
            Some(b'{') => self.object(depth)?,
            Some(b'[') => self.array(depth)?,
            Some(b'"') => Json::String(self.string()?),
            Some(b'\'') if self.lang == Lang::Json5 => Json::String(self.string()?),
            Some(b'+' | b'.' | b'I' | b'N') if self.lang == Lang::Json5 => {
                Json::Number(self.number()?)
            }
            // A number starts with `-` or a digit.
            Some(b'-' | b'0'..=b'9') => Json::Number(self.number()?),
            // The only remaining possibilities are these three words. On a match, `word` advances
            // past the word.
            _ if self.word("true") => Json::Bool(true),
            _ if self.word("false") => Json::Bool(false),
            _ if self.word("null") => Json::Null,
            _ => return Err(self.error(Code::ExpectedValue)),
        };
        Ok(Node {
            path_id: String::new(),
            string_span: matches!(&value, Json::String(_))
                .then_some(start + 1..self.i.saturating_sub(1)),
            start,
            // After reading the value, `i` points to the byte just past it.
            end: self.i,
            value,
        })
    }

    /// Checks for the word at the current position and advances past it on a match. Leaves extra
    /// letters, such as the last letter in `truex`, for the parser to flag later.
    pub(super) fn word(&mut self, word: &str) -> bool {
        let found = self.s[self.i..].starts_with(word.as_bytes());
        if found {
            self.i += word.len();
        }
        found
    }

    /// Reads an object enclosed by `{` and `}` with comma-separated `"key": value` pairs. `depth`
    /// is the object's own depth. Its values are one level deeper. Preserves duplicate keys in
    /// source order.
    fn object(&mut self, depth: usize) -> Result<Json, Error> {
        // Advance past `{`.
        self.i += 1;
        let mut members = Vec::new();
        self.space()?;
        // Check for an empty object `{}`.
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Object(members));
        }
        loop {
            let start = self.i;
            let name = match self.peek() {
                Some(b'"') => self.string()?,
                Some(b'\'') if self.lang == Lang::Json5 => self.string()?,
                _ if self.lang == Lang::Json5 => {
                    let (name, end) = super::identifier(self.text, start)
                        .ok_or_else(|| self.error(Code::ExpectedKey))?;
                    self.i = end;
                    name
                }
                _ => return Err(self.error(Code::ExpectedKey)),
            };
            let name_at = start..self.i;
            self.space()?;
            if self.peek() != Some(b':') {
                return Err(self.error(Code::ExpectedColon));
            }
            // Advance past `:`.
            self.i += 1;
            self.space()?;
            let value = self.value(depth + 1)?;
            members.push(Member {
                name,
                name_at,
                value,
            });
            self.space()?;
            // After a member, a comma introduces the next member and `}` ends the object.
            match self.peek() {
                Some(b',') => {
                    if self.comma(b'}')? {
                        return Ok(Json::Object(members));
                    }
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Object(members));
                }
                _ => return Err(self.error(Code::ExpectedCommaOrBrace)),
            }
        }
    }

    /// Reads an array of comma-separated values enclosed by `[` and `]`. `depth` is the array's own
    /// depth. Its values are one level deeper.
    fn array(&mut self, depth: usize) -> Result<Json, Error> {
        // Advance past `[`.
        self.i += 1;
        let mut items = Vec::new();
        self.space()?;
        // Check for an empty array `[]`.
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.space()?;
            // After a value, a comma introduces the next value and `]` ends the array.
            match self.peek() {
                Some(b',') => {
                    if self.comma(b']')? {
                        return Ok(Json::Array(items));
                    }
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.error(Code::ExpectedCommaOrBracket)),
            }
        }
    }

    /// Skips the comma, whitespace, and permitted comments. If `close` follows, JSONC and JSON5
    /// consume it and return `true`. Strict JSON reports the trailing comma at its own position.
    fn comma(&mut self, close: u8) -> Result<bool, Error> {
        // Save the comma's position for error reporting.
        let comma = self.i;
        self.i += 1;
        self.space()?;
        if self.peek() == Some(close) {
            if self.lang != Lang::Json {
                self.i += 1;
                return Ok(true);
            }
            return Err(Error {
                at: comma,
                code: Code::TrailingComma,
            });
        }
        Ok(false)
    }
}

//! Decodes strings and validates numbers while preserving their original notation. JSON5 also
//! allows single quotes, line continuations, and additional number formats.
use super::Error;
use super::parser::Parser;
use crate::model::Lang;
use crate::model::ParseErrorCode as Code;

impl Parser<'_> {
    /// Reads from the opening quote to its match and decodes escapes. In JSON5 a backslash can also
    /// join two lines.
    pub(super) fn string(&mut self) -> Result<String, Error> {
        let quote = self.s[self.i];
        self.i += 1;
        let mut out = String::new();
        // Quotes and backslashes are ASCII, so splitting at these boundaries can't break a UTF-8
        // character.
        let mut run = self.i;
        loop {
            // The input ended before the closing quote.
            let Some(c) = self.peek() else {
                return Err(self.error(Code::UnclosedString));
            };
            match c {
                // At the closing quote, copy the last segment and advance past the quote.
                q if q == quote => {
                    out.push_str(&self.text[run..self.i]);
                    self.i += 1;
                    return Ok(out);
                }
                // Copy the preceding segment, decode the escape, and start the next segment just
                // after it.
                b'\\' => {
                    out.push_str(&self.text[run..self.i]);
                    self.escape(&mut out)?;
                    run = self.i;
                }
                // Treat a raw newline as an unterminated string and report the error at the end of
                // the line.
                b'\n' | b'\r' => return Err(self.error(Code::UnclosedString)),
                // JSON and JSONC require escapes for other control characters such as tabs.
                0x00..=0x1f if self.lang != Lang::Json5 => {
                    return Err(self.error(Code::ControlCharacter));
                }
                // Advance past ordinary bytes, including individual bytes of multibyte characters,
                // without copying them yet.
                _ => self.i += 1,
            }
        }
    }

    /// Decodes the character after a backslash. Errors point to the backslash.
    fn escape(&mut self, out: &mut String) -> Result<(), Error> {
        // Create the error here so it points to the backslash. Since `Error` is copyable, we can
        // reuse it below.
        let bad = self.error(Code::BadEscape);
        // Read the byte after the backslash. Reaching the end of the text here is an error.
        let c = self.s.get(self.i + 1).copied().ok_or(bad)?;
        // Advance past the backslash and the letter after it.
        self.i += 2;
        let ch = match c {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex4().ok_or(bad)?;
                // JSON escapes characters above U+FFFF with two `\u` sequences. A high surrogate
                // (D800 through DBFF) is followed immediately by a low surrogate.
                let pair =
                    (0xD800..0xDC00).contains(&first) && self.s[self.i..].starts_with(b"\\u");
                let low = if pair {
                    // Save the position and try to read the second `\u`.
                    let back = self.i;
                    self.i += 2;
                    match self.hex4() {
                        // A low surrogate (DC00 through DFFF) completes the pair. Combine the two.
                        Some(low) if (0xDC00..0xE000).contains(&low) => Some(low),
                        // This isn't the second half of a pair. Rewind so the next pass reads it as
                        // a separate escape.
                        _ => {
                            self.i = back;
                            None
                        }
                    }
                } else {
                    None
                };
                // Subtract D800 from the high surrogate for the upper 10 bits and DC00 from the low
                // surrogate for the lower 10 bits. Add 0x10000 to the combined value to get the
                // code point.
                let code = match low {
                    Some(low) => 0x10000 + ((first - 0xD800) << 10) + (low - 0xDC00),
                    None => first,
                };
                // A lone surrogate isn't a valid `char`. Use U+FFFD, which displays as the
                // replacement character.
                char::from_u32(code).unwrap_or('\u{fffd}')
            }
            _ if self.lang == Lang::Json5 => {
                self.i -= 1;
                let ch = self.text[self.i..].chars().next().ok_or(bad)?;
                self.i += ch.len_utf8();
                match ch {
                    'x' => {
                        let pair = self
                            .text
                            .get(self.i..self.i + 2)
                            .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
                            .ok_or(bad)?;
                        self.i += 2;
                        char::from(u8::from_str_radix(pair, 16).map_err(|_| bad)?)
                    }
                    'v' => '\u{b}',
                    '0' if !self.peek().is_some_and(|b| b.is_ascii_digit()) => '\0',
                    '0'..='9' => return Err(bad),
                    '\r' => {
                        if self.peek() == Some(b'\n') {
                            self.i += 1;
                        }
                        return Ok(());
                    }
                    '\n' | '\u{2028}' | '\u{2029}' => return Ok(()),
                    other => other,
                }
            }
            _ => return Err(bad),
        };
        out.push(ch);
        Ok(())
    }

    /// Reads 4 hexadecimal digits, advances past them, and returns their value. If fewer than 4
    /// characters remain or any character isn't a hexadecimal digit, returns `None` without
    /// advancing.
    fn hex4(&mut self) -> Option<u32> {
        let digits = self.s.get(self.i..self.i + 4)?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let value = digits
            .iter()
            .fold(0, |n, d| n * 16 + char::from(*d).to_digit(16).unwrap_or(0));
        self.i += 4;
        Some(value)
    }

    /// Checks a number against the current syntax. Errors point to its start.
    pub(super) fn number(&mut self) -> Result<String, Error> {
        let start = self.i;
        let bad = Error {
            at: start,
            code: Code::BadNumber,
        };
        let extended = self.lang == Lang::Json5;
        if self.peek() == Some(b'-') || extended && self.peek() == Some(b'+') {
            self.i += 1;
        }
        if extended {
            if self.word("Infinity") || self.word("NaN") {
                return Ok(self.text[start..self.i].to_owned());
            }
            if self.word("0x") || self.word("0X") {
                let from = self.i;
                while self.peek().is_some_and(|b| b.is_ascii_hexdigit()) {
                    self.i += 1;
                }
                if self.i == from {
                    return Err(bad);
                }
                return Ok(self.text[start..self.i].to_owned());
            }
        }
        let leading_dot = self.peek() == Some(b'.');
        match self.peek() {
            Some(b'.') if extended => {}
            // A digit can't follow a leading `0`. For example, `01` is invalid.
            Some(b'0') => {
                self.i += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(bad);
                }
            }
            Some(b'1'..=b'9') => {
                self.digits();
            }
            // No valid number starts here after the optional sign.
            _ => return Err(bad),
        }
        // In JSON5 at least one side of the decimal point must have digits.
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !self.digits() && (!extended || leading_dot) {
                return Err(bad);
            }
        }
        // The exponent starts with `e` or `E`, followed by an optional sign and at least one digit.
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !self.digits() {
                return Err(bad);
            }
        }
        // Numbers contain only ASCII bytes, so slicing at these offsets preserves the original
        // notation.
        Ok(self.text[start..self.i].to_owned())
    }

    /// Skips a run of digits and returns `false` if there are none.
    fn digits(&mut self) -> bool {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i > start
    }
}

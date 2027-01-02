//! Locates values written by defaults write and plutil. Splits the original text into arguments
//! without expanding variables or running commands.

use std::ops::Range;

use super::patterns::{ENV_REF, PLIST_WRITE, SECRET_NAME};
use super::{line_by_line, plainly_not_a_secret_argument, plist_print::unquote};

/// The number of bytes that the arguments of a command without a secret can take before the search
/// goes on after them instead of inside them. This keeps long text with unclosed quotes fast.
const ARGUMENTS: usize = 1024;

/// Scans each argument only once, even if it contains another command pattern. A sentence can
/// mention the command before it shows one, so arguments count only if they hide something.
pub(super) fn find(text: &str, out: &mut Vec<Range<usize>>) {
    let mut at = 0;
    let mut quotes = Quotes::default();
    for caps in PLIST_WRITE.captures_iter(text) {
        let Some(start) = caps.whole() else {
            continue;
        };
        if start.range.end <= at {
            continue;
        }
        let outer = quotes.at(text, start.range.start);
        let hidden = out.len();
        at = start.range.end;
        if let Some(key) = caps.name("key") {
            if let Some(value) = word(text, &mut at, outer) {
                hide(text, value, Some(key.text), out);
            }
        } else {
            defaults(text, &mut at, outer, out);
        }
        if out.len() == hidden && at - start.range.end <= ARGUMENTS {
            at = start.range.end;
        }
    }
}

/// Tracks quotes around a command on the same line, as in a JSON field or an argument to sh -c.
/// Multiple commands share a cursor that moves only forward.
#[derive(Default)]
struct Quotes {
    scanned: usize,
    open: Option<u8>,
    escape: bool,
}

impl Quotes {
    /// Reads from the start of the previous command to the start of this one. Resets the quote
    /// state after a newline.
    fn at(&mut self, text: &str, start: usize) -> Option<u8> {
        let bytes = text.as_bytes();
        for at in self.scanned..start {
            // An apostrophe inside a word like "It's" isn't a quotation mark.
            let apostrophe = bytes[at] == b'\''
                && at > 0
                && bytes[at - 1].is_ascii_alphanumeric()
                && bytes[at + 1].is_ascii_alphabetic();
            match (self.open, bytes[at]) {
                (_, b'\n') => {
                    self.open = None;
                    self.escape = false;
                }
                _ if self.escape => self.escape = false,
                (None | Some(b'"'), b'\\') => self.escape = true,
                (None, b @ (b'\'' | b'"')) if !apostrophe => self.open = Some(b),
                (Some(q), b) if q == b => self.open = None,
                _ => {}
            }
        }
        self.scanned = start;
        self.open
    }
}

/// Reads the domain, key, and optional type in order. Collections and data can span multiple
/// arguments, so the scan continues to the end of the command.
fn defaults(text: &str, at: &mut usize, outer: Option<u8>, out: &mut Vec<Range<usize>>) {
    let Some(domain) = word(text, at, outer) else {
        return;
    };
    if &text[domain] == "-app" {
        word(text, at, outer);
    }
    let Some(name) = word(text, at, outer) else {
        return;
    };
    let (_, key) = unquote(&text[name]);
    if !SECRET_NAME.is_match(key) {
        return;
    }
    let Some(first) = word(text, at, outer) else {
        return;
    };
    match unquote(&text[first.clone()]).1 {
        "-array" | "-array-add" | "-dict" | "-dict-add" | "-data" | "-add" => {
            while let Some(value) = word(text, at, outer) {
                hide(text, value, None, out);
            }
        }
        "-string" | "-int" | "-integer" | "-float" | "-bool" | "-boolean" | "-date" | "-json"
        | "-xml" => {
            if let Some(value) = word(text, at, outer) {
                hide(text, value, Some(key), out);
            }
        }
        _ => hide(text, first, Some(key), out),
    }
}

/// Keeps an argument readable if it contains only a variable reference. In a collection, every
/// argument belongs to the sensitive value, so individual key names need no further checks.
fn hide(text: &str, range: Range<usize>, key: Option<&str>, out: &mut Vec<Range<usize>>) {
    let (skip, value) = unquote(&text[range.clone()]);
    if match key {
        Some(key) => plainly_not_a_secret_argument(key, value),
        None => ENV_REF.is_match(value),
    } {
        return;
    }
    let start = range.start + skip;
    out.extend(line_by_line(text, start..start + value.len()));
}

/// Reads a shell argument, which can consist of several joined parts. Single quotes preserve text
/// literally. Elsewhere a backslash escapes the next character.
fn word(text: &str, at: &mut usize, outer: Option<u8>) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    loop {
        match bytes.get(*at)? {
            b' ' | b'\t' => *at += 1,
            b'\\' if bytes.get(*at + 1) == Some(&b'\n') => *at += 2,
            b'#' => return None,
            _ => break,
        }
    }
    let start = *at;
    let mut quote = None;
    let mut escape = false;
    while let Some(&byte) = bytes.get(*at) {
        // Find the end of the outer string first. JSON-escaped quotes still belong to the inner
        // command and can form a single argument with the preceding text.
        if Some(byte) == outer {
            break;
        }
        let b = if outer == Some(b'"')
            && byte == b'\\'
            && matches!(bytes.get(*at + 1), Some(b'"' | b'\\'))
        {
            *at += 1;
            bytes[*at]
        } else {
            byte
        };
        match (quote, b) {
            _ if escape => escape = false,
            (None, b' ' | b'\t' | b'\n' | b'\r' | b';' | b'|' | b'&' | b'<' | b'>' | b')') => break,
            (None, b'\'' | b'"') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            (None | Some(b'"'), b'\\') => escape = true,
            _ => {}
        }
        *at += 1;
    }
    (*at > start).then_some(start..*at)
}

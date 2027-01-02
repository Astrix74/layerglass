//! Classifies plain YAML scalars as numbers, literals, or strings under the core schema and finds
//! the end of quoted scalars. Once `yaml/mod.rs` finds a value, it uses these functions to
//! determine its color and extent.

use super::spaces;
use crate::model::TokenKind;

/// Values highlighted as literals when unquoted, per the YAML 1.2 core schema (section 10.3.2). The
/// YAML 1.1 literals `yes`, `no`, `on`, and `off` are ordinary strings in 1.2, so they're omitted.
const LITERALS: &[&str] = &[
    "true", "True", "TRUE", "false", "False", "FALSE", "null", "Null", "NULL", "~",
];

/// Finds the end of a quoted value. Double quotes allow backslash escapes. Inside single quotes,
/// two consecutive single quotes represent one. A value can span lines, but each nonblank
/// continuation line must be indented past column `limit`. Less indentation leaves the value
/// unterminated on the preceding line. Returns the position after the closing quote or, for an
/// unterminated value, the end of its last line or the end of the text.
pub(super) fn quoted_end(b: &[u8], at: usize, quote: u8, limit: usize) -> usize {
    let mut i = at + 1;
    while let Some(&c) = b.get(i) {
        if c == quote {
            if quote == b'\'' && b.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            return i + 1;
        }
        match c {
            b'\\' if quote == b'"' => i += 2,
            b'\n' => {
                let next = i + 1;
                let indent = spaces(b, next);
                let blank = matches!(b.get(next + indent), None | Some(b'\n'));
                if !blank && indent <= limit {
                    return i;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    b.len()
}

/// Classifies an unquoted value for highlighting by its form. Recognizes numbers and literals such
/// as `true` and treats everything else as a string.
pub(super) fn kind_of(value: &str) -> TokenKind {
    if LITERALS.contains(&value) {
        TokenKind::Keyword
    } else if is_number(value) {
        TokenKind::Number
    } else {
        TokenKind::String
    }
}

/// Checks whether an unquoted value is a number under the YAML 1.2 core schema (section 10.3.2).
/// This includes decimal integers, integers starting with `0o` or `0x`, decimals, numbers in
/// exponential notation, `.inf`, and `.nan`. Values such as `1.2.3` and `v1` are strings.
fn is_number(value: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if let Some(octal) = value.strip_prefix("0o") {
        return !octal.is_empty() && octal.bytes().all(|c| matches!(c, b'0'..=b'7'));
    }
    if let Some(hex) = value.strip_prefix("0x") {
        return !hex.is_empty() && hex.bytes().all(|c| c.is_ascii_hexdigit());
    }
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") || matches!(value, ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    // The exponent must be an integer with an optional sign.
    let mantissa = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => {
            if !digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)) {
                return false;
            }
            mantissa
        }
        None => unsigned,
    };
    match mantissa.split_once('.') {
        // `1.5`, `1.`, and `.5` are all decimals.
        Some((whole, fraction)) => {
            (digits(whole) && (fraction.is_empty() || digits(fraction)))
                || (whole.is_empty() && digits(fraction))
        }
        None => digits(mantissa),
    }
}

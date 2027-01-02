//! Handles strings and numbers with similar syntax across languages. Each lexer uses these
//! functions to find the end of a string or number and then classifies it. For example, a JSON
//! string followed by a colon is a key.

/// Finds the end of a string delimited by `quote`. `from` is the position after the opening quote.
/// When `escapes` is true, a backslash escapes the next character, so `\"` doesn't end the string
/// and a trailing backslash continues it on the next line. When `multiline` is false, an unfinished
/// string stops at the end of the line. Returns the position after the closing quote or, if it's
/// missing, the end of the line or text.
pub(crate) fn string_end(
    b: &[u8],
    from: usize,
    quote: u8,
    escapes: bool,
    multiline: bool,
) -> usize {
    let mut i = from;
    while let Some(&c) = b.get(i) {
        if c == quote {
            return i + 1;
        }
        match c {
            b'\\' if escapes => i += 2,
            b'\n' if !multiline => return i,
            _ => i += 1,
        }
    }
    // Skipping two bytes for a backslash can overshoot the end, so use the text length instead of
    // `i`.
    b.len()
}

/// Finds the end of a triple-quoted string, such as Python's `"""` or TOML's `'''`. Both can span
/// lines. `from` is the position after the three opening quotes. `escapes` has the same meaning as
/// in [`string_end`]. Returns the position after the three closing quotes or the end of the text if
/// the string is unfinished.
pub(super) fn triple_end(b: &[u8], from: usize, quote: u8, escapes: bool) -> usize {
    let mut i = from;
    while let Some(&c) = b.get(i) {
        if c == b'\\' && escapes {
            i += 2;
        } else if c == quote && b.get(i + 1) == Some(&quote) && b.get(i + 2) == Some(&quote) {
            return i + 3;
        } else {
            i += 1;
        }
    }
    b.len()
}

/// Finds the end of a C-style number as used in JavaScript and Python. Handles integers, fractions,
/// exponents, integers prefixed with `0x`, `0o`, or `0b`, digit separators (`_`), and letter
/// suffixes such as JavaScript's `n` for big integers and Python's `j` for imaginary numbers.
/// `from` points to the first digit or the leading decimal point in forms like `.5`.
pub(super) fn number_end(b: &[u8], from: usize) -> usize {
    // In hexadecimal, `e` is a digit and doesn't introduce an exponent.
    let hex = b.get(from) == Some(&b'0') && matches!(b.get(from + 1), Some(b'x' | b'X'));
    let mut i = from;
    let mut dot = false;
    while let Some(&c) = b.get(i) {
        if c == b'.' && !dot && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            // A number has only one decimal point. The second dot in `1.5.toFixed` introduces a
            // property name.
            dot = true;
            i += 1;
        } else if matches!(c, b'e' | b'E')
            && !hex
            && matches!(b.get(i + 1), Some(b'+' | b'-'))
            && b.get(i + 2).is_some_and(u8::is_ascii_digit)
        {
            // An exponent may have a sign, as in `1e-9`.
            i += 3;
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            i += 1;
        } else {
            break;
        }
    }
    i
}

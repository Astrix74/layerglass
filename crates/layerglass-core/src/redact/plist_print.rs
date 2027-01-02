//! plutil -p prints quotes and newlines in values verbatim. Code also uses arrows, so only printed
//! fields use indentation to locate the next field.

use std::ops::Range;
use std::sync::LazyLock;

use super::{Pattern, harmless, patterns::SECRET_NAME, plist_text::add_lines};

/// Dictionary keys are quoted and array indices are numeric. An unquoted name could also be a
/// parameter of a JavaScript arrow function.
static FIELD: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(r#"(?:\\?"[^"\r\n]*"|\\?'[^'\r\n]*'|[0-9]+)[ \t]*=>[ \t]*"#));

/// An opening brace in code can also start a statement block. It counts as a collection only when a
/// dictionary member follows.
static MEMBER: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(r#"^\s*(?:"[^"\n]*"|'[^'\n]*'|:?[a-zA-Z0-9_]+)\s*(?:=>|:[^:])"#));

/// Scans each line for printed fields and arrows in code. After reading a collection in code by
/// matching its delimiters, the scan skips its inner fields to avoid duplicate work.
pub(super) fn find(text: &str, out: &mut Vec<Range<usize>>) {
    let mut root = None;
    let mut inside = None;
    let mut offset = 0;
    let mut consumed = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let at = offset + indent;
        offset += line.len();
        let body = body.trim_end();
        if body.is_empty() || offset <= consumed {
            continue;
        }
        let mut fields = FIELD.find_iter(body).peekable();
        if let Some(level) = inside {
            let sibling = fields.peek().is_some_and(|field| field.start == 0);
            if indent > level || !(sibling || body.starts_with([']', '}', ')'])) {
                out.push(at..at + body.len());
                continue;
            }
            inside = None;
        }
        if root.is_some_and(|level| indent <= level) {
            root = None;
        }
        if matches!(body, "{" | "[") {
            root.get_or_insert(indent);
            continue;
        }
        while let Some(field) = fields.next() {
            if at + field.start < consumed {
                continue;
            }
            let header = body[field.clone()]
                .trim_end()
                .trim_end_matches("=>")
                .trim_end();
            let key = header.trim_matches(['"', '\'', '\\']);
            if !SECRET_NAME.is_match(key) {
                continue;
            }
            let start = at + field.end;
            let raw = &body[field.end..];
            let alone = field.start == 0 && fields.peek().is_none();
            // The length and byte markers identify a single-line Data excerpt without reading
            // ahead.
            if alone
                && raw.starts_with("{length = ")
                && raw.contains(", bytes = ")
                && raw.ends_with('}')
            {
                out.push(start..start + raw.len());
                break;
            }
            if alone && printed_field(root.is_some(), header, raw, &text[offset..]) {
                let (skip, value) = unquote(raw);
                if !harmless(key, value) {
                    out.push(start + skip..start + skip + value.len());
                }
                inside = Some(indent);
                break;
            }
            if let Some(open) = collection_start(&text[start..]) {
                consumed = collection(text, start + open, out);
            } else if raw.starts_with(['"', '\'']) || raw.starts_with(r#"\""#) {
                let Some(mut content) = literal(raw) else {
                    // An excerpt may start partway through the printed output, with no opening
                    // delimiter and only part of a value.
                    inside = Some(indent);
                    out.push(start..at + body.len());
                    break;
                };
                // Even a single line of output can contain unescaped quotes, as in "one"two". Mask
                // the rest of the value even if the opening container delimiter is missing.
                if alone
                    && raw.ends_with('"')
                    && raw[content.end + 1..].starts_with(char::is_alphanumeric)
                {
                    content.end = raw.len() - 1;
                }
                if !harmless(key, &raw[content.clone()]) {
                    out.push(start + content.start..start + content.end);
                }
                consumed = start + content.end + content.start;
            }
        }
    }
}

/// plutil prints the root delimiter on its own line and indents keys in double quotes. The line
/// after a container opens holds a quoted member or a numeric index rather than a statement in a
/// Rust match arm. In code, a trailing comma usually ends the item.
fn printed_field(in_root: bool, header: &str, raw: &str, rest: &str) -> bool {
    if !in_root || !header.starts_with('"') {
        return false;
    }
    if matches!(raw, "{" | "[") {
        let next = rest.trim_start().lines().next().unwrap_or_default();
        return next.starts_with(['}', ']'])
            || FIELD.find(next).is_some_and(|field| field.start == 0);
    }
    if raw.starts_with('"') {
        // Text immediately after a quote means the quote belongs to the printed value. Code
        // wouldn't use that syntax.
        let inner =
            literal(raw).is_some_and(|c| raw[c.end + 1..].starts_with(char::is_alphanumeric));
        // A quote and comma can also occur inside a string. In that case the next line still has
        // the closing quote.
        let next = rest.lines().next().unwrap_or_default().trim();
        return raw.ends_with('"')
            || inner
            || (raw.ends_with(',')
                && next
                    .strip_suffix('"')
                    .is_some_and(|tail| !tail.contains('"')));
    }
    raw.starts_with("{length = ") || raw.parse::<f64>().is_ok()
}

/// Finds the opening delimiter of an array or dictionary in code. PHP also allows array(...).
fn collection_start(value: &str) -> Option<usize> {
    let trimmed = value.trim_start();
    let at = value.len() - trimmed.len();
    if trimmed.starts_with('[')
        || trimmed
            .strip_prefix('{')
            .is_some_and(|s| MEMBER.is_match(s))
    {
        Some(at)
    } else {
        trimmed.starts_with("array(").then_some(at + "array".len())
    }
}

/// Scans to the matching delimiter and masks only the string values of collection members. Key
/// names and function arguments stay readable. Delimiters inside strings don't count toward
/// matching.
fn collection(text: &str, start: usize, out: &mut Vec<Range<usize>>) -> usize {
    let mut depth = 0;
    let mut call = None;
    let mut at = start;
    while let Some(&b) = text.as_bytes().get(at) {
        match b {
            // Ignore quotes and delimiters inside comments when matching pairs.
            b'#' | b'/' if b == b'#' || text[at..].starts_with("//") => {
                at += text[at..].find('\n').unwrap_or(text.len() - at);
                continue;
            }
            b'/' if text[at..].starts_with("/*") => {
                at += 2;
                at += text[at..].find("*/").map_or(text.len() - at, |n| n + 2);
                continue;
            }
            b'[' | b'{' | b'(' => {
                depth += 1;
                if b == b'(' && !text[..at].ends_with("array") {
                    call.get_or_insert(depth);
                }
            }
            b']' | b'}' | b')' => {
                if call == Some(depth) {
                    call = None;
                }
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            b'"' | b'\'' => {
                let Some(value) = literal(&text[at..]) else {
                    add_lines(text, at + 1..text.len(), out);
                    return text.len();
                };
                let content = at + value.start..at + value.end;
                at = content.end;
                let tail = text[at + 1..].trim_start();
                if call.is_none()
                    && !tail.starts_with("=>")
                    && !tail.starts_with(':')
                    && !harmless("", &text[content.clone()])
                {
                    add_lines(text, content, out);
                }
            }
            _ => {}
        }
        at += 1;
    }
    at
}

/// Finds the quote matching the opening quote and returns the range between them. Also accepts
/// JSON-escaped double quotes.
fn literal(value: &str) -> Option<Range<usize>> {
    if let Some(rest) = value.strip_prefix(r#"\""#) {
        return Some(2..2 + rest.find(r#"\""#)?);
    }
    let mut bytes = value.bytes().enumerate();
    let (_, quote) = bytes.next()?;
    while let Some((at, b)) = bytes.next() {
        if b == quote {
            return Some(1..at);
        }
        if b == b'\\' {
            bytes.next();
        }
    }
    None
}

/// Removes only the outermost pair of matching quotes. Inner quotes remain part of the value.
pub(super) fn unquote(word: &str) -> (usize, &str) {
    for quote in ["\"", "'", "\\\""] {
        if let Some(inner) = word.strip_prefix(quote).and_then(|s| s.strip_suffix(quote)) {
            return (quote.len(), inner);
        }
    }
    (0, word)
}

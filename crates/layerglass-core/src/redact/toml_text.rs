//! Finds secrets in TOML files that fail to parse, using the table headers and assignments that are
//! still recognizable.
use super::patterns::SECRET_NAME;
use std::ops::Range;

/// Adds two cases to the ordinary text patterns. A sensitive key hides a whole array, inline table
/// or multiline string, and a sensitive table hides every value in it. The line that broke the file
/// may be in such a table, so a line there without `=` is hidden as well.
pub(crate) fn damaged_toml(text: &str) -> Vec<Range<usize>> {
    let mut found = super::find(text);
    let mut table = false;
    let mut at = 0;
    let mut covered = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        if at - line.len() < covered {
            continue;
        }
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if let Some(name) = table_name(body) {
            table = sensitive(name);
            continue;
        }
        let value = match body.split_once('=') {
            Some((name, value)) if table || sensitive(name) => value.trim_start(),
            None if table => body,
            _ => continue,
        };
        let start = at - value.len();
        if value.starts_with(['[', '{']) {
            // Arrays and inline tables use the same quotes and delimiters as YAML flow collections.
            let range = super::yaml_text::flow_range(text, start);
            covered = range.end;
            found.push(range);
        } else if let Some(quote) = ["\"\"\"", "'''"].into_iter().find(|q| value.starts_with(q)) {
            let inside = start + quote.len();
            covered = text[inside..]
                .find(quote)
                .map_or(text.len(), |end| inside + end + quote.len());
            found.push(start..covered);
        } else if table && !value.trim_end().is_empty() {
            found.push(start..start + value.trim_end().len());
        }
    }
    super::ordered(text, found)
}

/// Returns the name in a `[table]` or `[[table]]` header. A header without `]` counts, because that
/// may be what broke the file. Returns `None` for an array element such as `["a"],`.
fn table_name(line: &str) -> Option<&str> {
    let name = line.strip_prefix('[')?;
    let name = name.strip_prefix('[').unwrap_or(name);
    let Some((name, rest)) = name.split_once(']') else {
        return name.split('#').next();
    };
    let rest = rest.trim_start_matches(']').trim_start();
    (rest.is_empty() || rest.starts_with('#')).then_some(name)
}

/// Checks each part of a dotted name such as `service."api-keys"` and ignores periods in quotes.
fn sensitive(name: &str) -> bool {
    let mut quote = None;
    name.split(|c| {
        match quote {
            Some(open) if c == open => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None => return c == '.',
            Some(_) => {}
        }
        false
    })
    .any(|part| SECRET_NAME.is_match(part.trim().trim_matches(['"', '\''])))
}

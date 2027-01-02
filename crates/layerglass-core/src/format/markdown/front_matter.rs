//! Locates Markdown front matter, provides the entry point for full YAML parsing, and defines field
//! rules. Readers get values from the scan tree. Body extraction and highlighting share the same
//! boundaries.

/// Returns the byte range of the front matter within the file, excluding both delimiter lines.
/// Locates the content even if the YAML is malformed.
pub(crate) fn header_range(text: &str) -> Option<std::ops::Range<usize>> {
    let first = text.split_once('\n')?;
    if first.0.trim_end() != "---" {
        return None;
    }
    let start = first.0.len() + 1;
    let mut at = start;
    for line in text[start..].split_inclusive('\n') {
        if matches!(line.trim_end(), "---" | "...") {
            return Some(start..at);
        }
        at += line.len();
    }
    None
}

/// Parses Markdown front matter while preserving byte offsets in the source. Returns `None` if the
/// delimiters are missing and reports syntax errors separately.
pub(crate) fn parse(
    text: &str,
) -> Option<Result<crate::format::json::Node, crate::format::json::Error>> {
    let range = header_range(text)?;
    Some(crate::format::yaml::parse(
        &text[range.clone()],
        range.start,
    ))
}

/// Checks whether a front matter boolean field uses one of the accepted spellings of true, ignoring
/// case. See "Frontmatter reference" in the official documentation at
/// <https://code.claude.com/docs/en/skills>.
pub(crate) fn is_true(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1"
    )
}

/// Checks for a false value in front matter, ignoring case, per the same documentation as
/// [`is_true`].
pub(crate) fn is_false(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "false" | "no" | "off" | "0"
    )
}

/// Returns two independent restrictions. Any true `disable-model-invocation` blocks the model, and
/// any false `user-invocable` blocks the user. Both can apply at once. See "Frontmatter reference"
/// and "Control who invokes a skill" at <https://code.claude.com/docs/en/skills>.
pub(crate) fn invocation(fields: &[crate::model::Field]) -> (bool, bool) {
    // Check whether any value of field `name` satisfies `test`.
    let says = |name: &str, test: fn(&str) -> bool| {
        fields.iter().any(|f| f.name == name && test(&f.value.text))
    };
    (
        says("disable-model-invocation", is_true),
        says("user-invocable", is_false),
    )
}

/// Splits at commas outside quotes and braces, strips quotes from each part, and drops empty parts.
pub(crate) fn split_list(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut quote = None;
    // Track the nesting depth of braces.
    let mut depth = 0_u32;
    // Track where the current part starts.
    let mut start = 0;
    for (i, c) in value.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '{') => depth += 1,
            // An extra `}` can't take the depth below zero.
            (None, '}') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                parts.push(&value[start..i]);
                // A comma takes one byte. The next part starts just after it.
                start = i + 1;
            }
            _ => {}
        }
    }
    // Add the last part.
    parts.push(&value[start..]);
    parts
        .into_iter()
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Trims surrounding whitespace, then removes one pair of single or double quotes enclosing the
/// entire value.
fn unquote(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|v| v.strip_suffix(quote))
        {
            return inner.to_owned();
        }
    }
    value.to_owned()
}

//! Reads the `meta` block at the start of a saved workflow script. See "What the saved script looks
//! like" at <https://code.claude.com/docs/en/workflows>. Extracts strings from the object's source
//! text without ever running the script. The dynamic workflow reader (`tools/claude/workflows.rs`)
//! uses it to get the name, description, and phase titles.

/// The contents of a workflow's `meta` block.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    /// The top-level `name` in `meta`.
    pub name: Option<String>,
    /// The top-level `description` in `meta`.
    pub description: Option<String>,
    /// The `title` of each item in `phases`, in source order.
    pub phases: Vec<String>,
}

/// The start of a `meta` block, where the script exports a constant named `meta`.
const MARKER: &str = "export const meta";

/// Uses a small tokenizer to read the object after `export const meta =` without running the
/// script. Recognizes only strings, names, brackets, braces, and comments, skipping other
/// characters. Stops at the object's closing `}` and keeps whatever it can read. Extracts only the
/// top-level `name` and `description` from `meta` and each item's `title` in `phases`.
pub(crate) fn read(text: &str) -> Meta {
    let mut meta = Meta::default();
    // Start just after the first `{` following the marker. Read nothing if either the marker or the
    // `{` is missing.
    let Some(rest) = text
        .find(MARKER)
        .map(|at| &text[at + MARKER.len()..])
        .and_then(|rest| rest.split_once('{'))
        .map(|(_, rest)| rest)
    else {
        return meta;
    };
    // Depth 0 is just inside the object. Keys at depth 0 belong directly to `meta`.
    let mut depth = 0_u32;
    // The most recent name is the key for the next string value.
    let mut key: Option<String> = None;
    // Track whether we're inside the value of `phases`.
    let mut in_phases = false;
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // Enter one more level.
            '{' | '[' => depth += 1,
            '}' | ']' => {
                // A closing delimiter at depth 0 ends the `meta` object.
                if depth == 0 {
                    break;
                }
                depth -= 1;
                // Returning to depth 0 also ends the value of `phases`.
                if depth == 0 {
                    in_phases = false;
                }
            }
            // Skip a single-line comment.
            '/' if chars.peek() == Some(&'/') => {
                for rest in chars.by_ref() {
                    if rest == '\n' {
                        break;
                    }
                }
            }
            // For a `/* */` comment, skip to `*/`.
            '/' if chars.peek() == Some(&'*') => {
                let mut last = ' ';
                for rest in chars.by_ref() {
                    if last == '*' && rest == '/' {
                        break;
                    }
                    last = rest;
                }
            }
            // Read a string up to the matching single quote, double quote, or backtick. Take the
            // character after a backslash literally.
            '\'' | '"' | '`' => {
                let mut value = String::new();
                while let Some(inner) = chars.next() {
                    match inner {
                        // `extend` appends the character after the backslash or nothing if the text
                        // has ended.
                        '\\' => value.extend(chars.next()),
                        _ if inner == c => break,
                        _ => value.push(inner),
                    }
                }
                // Identify the key for this string. Look for `name` and `description` at depth 0
                // and `title` inside `phases`.
                match (key.as_deref(), depth) {
                    (Some("name"), 0) => meta.name = Some(value),
                    (Some("description"), 0) => meta.description = Some(value),
                    (Some("title"), _) if in_phases => meta.phases.push(value),
                    _ => {}
                }
                // This key now has a value.
                key = None;
            }
            // Colons, commas, and whitespace have no effect.
            ':' | ',' | ' ' | '\t' | '\n' | '\r' => {}
            // A name starts with a letter or `_`. Read the whole word as the key for the next
            // value.
            _ if c.is_alphabetic() || c == '_' => {
                let mut word = String::from(c);
                while let Some(next) = chars.peek() {
                    if !next.is_alphanumeric() && *next != '_' {
                        break;
                    }
                    word.push(*next);
                    chars.next();
                }
                // At depth 0, the value following `phases` is the list of phases.
                in_phases |= depth == 0 && word == "phases";
                key = Some(word);
            }
            // Skip other characters such as digits and `=`.
            _ => {}
        }
    }
    meta
}

#[cfg(test)]
#[path = "../../tests/unit/format/workflow_meta.rs"]
mod tests;

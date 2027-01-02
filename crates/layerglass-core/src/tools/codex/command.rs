//! Codex session records store argument arrays, while review progress stores a command joined into
//! one line. Both use the same rule to recognize shells.

use std::path::Path;

/// Omits a known shell wrapper only for a single script passed with `-c`, `-lc`, `-ic`, or `-ilc`.
fn script<S: AsRef<str>>(command: &[S]) -> Option<&str> {
    let [program, flag, text] = command else {
        return None;
    };
    let name = Path::new(program.as_ref()).file_name()?.to_str()?;
    (matches!(name, "zsh" | "bash" | "sh" | "dash" | "ksh" | "fish")
        && matches!(flag.as_ref(), "-c" | "-lc" | "-ic" | "-ilc"))
    .then_some(text.as_ref())
}

/// Preserves all script lines in the expanded timeline. For ordinary commands, keeps the program
/// name and arguments.
pub(super) fn full(command: &[String]) -> String {
    if let Some(text) = script(command) {
        return text.to_owned();
    }
    command
        .iter()
        .map(|arg| {
            if arg.is_empty()
                || arg.contains(char::is_whitespace)
                || arg.contains(['\'', '"', '\\'])
            {
                format!("'{}'", arg.replace('\'', r"'\''"))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Shows only the first line in progress updates. Keeps the original command if it has extra
/// arguments, compound commands, or unmatched quotes.
pub(super) fn progress(command: &str) -> String {
    let text = unwrap_command(command);
    text.as_deref()
        .unwrap_or(command)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Strips one layer of quoting and escaping from the script argument itself without expanding
/// variables or interpreting the script's syntax.
fn unwrap_command(command: &str) -> Option<String> {
    let blank = [' ', '\t'];
    let (program, rest) = command.split_once(blank)?;
    let (flag, word) = rest.trim_start_matches(blank).split_once(blank)?;
    let args = [program, flag, word.trim_matches(blank)];
    let word = script(&args)?;
    let mut chars = word.chars().peekable();
    let mut text = String::new();
    let mut quote = None;
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (None, '\'' | '"') => quote = Some(ch),
            (Some(q), _) if q == ch => quote = None,
            (None, '\\') => text.push(chars.next()?),
            (Some('"'), '\\') if matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) => {
                text.push(chars.next()?);
            }
            (None, c) if c.is_whitespace() || ";&|<>()`".contains(c) => return None,
            _ => text.push(ch),
        }
    }
    (quote.is_none() && !text.is_empty()).then_some(text)
}

//! Codex command rules live in `rules/*.rules`. Each `prefix_rule` specifies whether to allow a
//! command, ask first or forbid it (see "Understand rule fields" in
//! <https://learn.chatgpt.com/docs/agent-configuration/rules>). These files are programs in a small
//! language. Layerglass reads their declarations and never runs them.
//!
//! `tools/codex/mod.rs` calls `kind` for user rules, and `tools/codex/project.rs` calls
//! `in_project` for project rules. Each file gets one row, with individual rules grouped by
//! decision in the detail view.

use std::path::{Path, PathBuf};

use crate::model::ids;
use crate::model::{CommandRule, CommandRules, Detail, Group, Item, Kind, KindId, Source};
use crate::reading::Builder;

/// The start of a rule.
const CALL: &str = "prefix_rule(";

/// User rules in `rules/` under this setup's directory.
pub(super) fn kind(home: &Path, b: &mut Builder) -> Kind {
    of_folders([home.join("rules")], Source::User, b)
}

/// Reads command rules from `.codex/rules` in each trusted project configuration layer, from the
/// project root to the working directory (see
/// <https://learn.chatgpt.com/docs/agent-configuration/rules>).
pub(super) fn in_project<'a>(dirs: impl Iterator<Item = &'a Path>, b: &mut Builder) -> Kind {
    of_folders(dirs.map(|dir| dir.join(".codex/rules")), Source::Project, b)
}

/// Lists one row per `.rules` file directly in the specified directories. Excludes files in
/// subdirectories. `source` identifies where the rules come from.
fn of_folders(folders: impl IntoIterator<Item = PathBuf>, source: Source, b: &mut Builder) -> Kind {
    let mut items = Vec::new();
    for path in folders
        .into_iter()
        .flat_map(|folder| b.files_in(&folder, "rules"))
        .collect::<Vec<_>>()
    {
        let file = b.file(&path);
        // Read rules after masking secrets so any text copied into the report stays free of
        // secrets.
        let masked = b.loaded(&file).map(|l| l.masked_text()).unwrap_or_default();
        items.push(Item {
            id: ids::id('i', &["codexRules", &Builder::key(&path)]),
            group: Group::Plain,
            source,
            plugin: None,
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            file,
            lines: None,
            detail: Detail::CommandRules(read(&masked)),
        });
    }
    Kind {
        id: KindId::CodexRules,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Groups each `prefix_rule` in a file by decision. A missing `decision` defaults to `allow` (see
/// "Understand rule fields"). Omits undocumented values from all three groups. The documentation
/// doesn't specify how Codex handles them, so the reader avoids guessing and assumes they don't
/// count as allowed. Entries without a `pattern` don't count as rules. `text` already has secrets
/// masked.
fn read(text: &str) -> CommandRules {
    let mut rules = CommandRules::default();
    let code = without_comments(text);
    let mut rest = code.as_str();
    while let Some(at) = rest.find(CALL) {
        // Read the arguments up to the matching `)`.
        let after = &rest[at + CALL.len()..];
        let body = &after[..closing(after)];
        // Resume the search after this rule.
        rest = &after[body.len()..];
        let Some(pattern) = field(body, "pattern").map(pattern_words) else {
            continue;
        };
        let rule = CommandRule {
            pattern,
            // Use the first string in the value.
            justification: field(body, "justification").and_then(|v| quoted(v).into_iter().next()),
        };
        let decision = field(body, "decision").and_then(|v| quoted(v).into_iter().next());
        match decision.as_deref() {
            Some("forbidden") => rules.forbidden.push(rule),
            Some("prompt") => rules.prompt.push(rule),
            // Rules without a decision have always appeared under allowed commands.
            None | Some("allow") => rules.allow.push(rule),
            // The documentation lists only these three decisions. Layerglass doesn't know how Codex
            // handles other values such as `deny`, so it leaves those rules unclassified. They're
            // still visible in the full file.
            Some(_) => {}
        }
    }
    rules
}

/// Yields characters outside strings and their byte offsets so callers can slice the original code.
/// Strings end at a matching quote, and a backslash inside a string escapes the next character.
/// Skips the quotes themselves. Yields one character at a time so callers can stop as soon as they
/// find a match. Rule files keep growing, and scanning the rest of the file for every rule would
/// take quadratic time.
fn outside_strings(code: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    // Track the opening quote. `None` means we're outside a string.
    let mut quote = None;
    let mut chars = code.char_indices();
    std::iter::from_fn(move || {
        loop {
            let (at, c) = chars.next()?;
            match quote {
                // A backslash inside a string escapes the next character.
                Some(_) if c == '\\' => {
                    chars.next();
                }
                // A matching quote ends the string.
                Some(open) if c == open => quote = None,
                // Skip other characters inside the string.
                Some(_) => {}
                // A quote starts a string.
                None if c == '"' || c == '\'' => quote = Some(c),
                None => return Some((at, c)),
            }
        }
    })
}

/// Keeps each line up to the first `#` outside a string. The rest is a comment.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        // Find the first `#` outside a string, or use the whole line if there isn't one.
        let comment = outside_strings(line)
            .find(|(_, c)| *c == '#')
            .map_or(line.len(), |(at, _)| at);
        out.push_str(&line[..comment]);
        out.push('\n');
    }
    out
}

/// Finds the matching `)` for a call whose arguments start at the beginning of `text`. Matches
/// nested parentheses and ignores those in strings. Returns the end of the text if there's no
/// match.
fn closing(text: &str) -> usize {
    // Start at 1 because we're already inside `prefix_rule(`.
    let mut depth = 1;
    for (at, c) in outside_strings(text) {
        if "([{".contains(c) {
            depth += 1;
        } else if ")]}".contains(c) {
            depth -= 1;
            if depth == 0 {
                return at;
            }
        }
    }
    text.len()
}

/// Splits a value into list items or call arguments at top-level commas. Ignores commas inside
/// brackets, parentheses and strings.
fn top_level_parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (at, c) in outside_strings(text) {
        if "([{".contains(c) {
            depth += 1;
        } else if ")]}".contains(c) {
            depth -= 1;
        } else if c == ',' && depth == 0 {
            parts.push(&text[start..at]);
            start = at + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Extracts the named argument from a call and trims whitespace from both ends.
fn field<'t>(body: &'t str, name: &str) -> Option<&'t str> {
    top_level_parts(body).into_iter().find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (key.trim() == name).then(|| value.trim())
    })
}

/// Returns single- or double-quoted strings in order. A backslash quotes the next character
/// literally, so `\"` becomes `"`.
fn quoted(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '"' || c == '\'' {
            let mut word = String::new();
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    word.extend(chars.next());
                } else if inner == c {
                    break;
                } else {
                    word.push(inner);
                }
            }
            out.push(word);
        }
    }
    out
}

/// Formats `pattern` on one line. For example, `["gh", ["pr", "issue"], "view"]` becomes `gh
/// pr|issue view`. The nested list gives alternative words.
fn pattern_words(value: &str) -> String {
    let value = value.trim();
    // Strip the outer square brackets.
    let inner = value
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(value);
    top_level_parts(inner)
        .into_iter()
        // Join strings within an item with `|`.
        .map(|part| quoted(part).join("|"))
        .filter(|words| !words.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/codex/rules.rs"]
mod tests;

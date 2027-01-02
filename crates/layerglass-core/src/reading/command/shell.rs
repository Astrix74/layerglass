//! Reads command words. For shell commands, splits words and expands variables according to shell
//! rules. Otherwise, reads arguments as the program receives them.
//!
//! Only `command/mod.rs` uses this module. It recognizes just enough shell syntax to find paths,
//! including quotes, backslashes, `$variable`, pipes, `;`, redirections, and comments. It never
//! runs anything.

use super::{NoShell, Places};

/// The word after any of these shell keywords is still the command to run.
const LEADS_A_COMMAND: [&str; 8] = ["if", "then", "elif", "else", "while", "until", "do", "exec"];

/// One word in a command.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Word {
    /// The word with variables expanded. For shell commands, quotes and escape backslashes have
    /// also been removed.
    pub(super) text: String,
    /// Whether this word names the program the shell runs or is an argument to that program.
    pub(super) runs: bool,
}

/// The word in progress, with variables expanded. `None` means a variable's value is unknown, so
/// the entire word is ignored.
type Reading = Option<String>;

/// Reads words in a shell command, excluding comments and output redirection targets (words after
/// `>`). `command` contains the entire command and `places` defines the variables. Returns words in
/// written order, each marked to indicate whether it's the program to run.
pub(super) fn shell_words(command: &str, places: &Places) -> Vec<Word> {
    let mut words = Vec::new();
    // `None` means we're between words. `Some(None)` means the current word contains an unknown
    // variable. `Some(Some(text))` holds the known text of a word in progress.
    let mut word: Option<Reading> = None;
    // The previous symbol was `>`, so skip the next word, which names the output target.
    let mut skip_next = false;
    // Whether the next word names the program to run. A command starts in this state.
    let mut runs = true;
    let mut chars = command.chars().peekable();
    // After each word, determine whether the next word occupies the program name position.
    let mut finish = |word: &mut Option<Reading>, skip_next: &mut bool, runs: &mut bool| {
        if let Some(done) = word.take() {
            if !*skip_next && let Some(text) = done {
                // In `FOO=1 cmd`, `FOO=1` assigns a variable, so the next word still names the
                // program to run.
                let assignment = text.contains('=') && !text.starts_with(['/', '-']);
                // The same applies after keywords such as `if` and `then`.
                let leads = LEADS_A_COMMAND.contains(&text.as_str());
                words.push(Word { text, runs: *runs });
                *runs = *runs && (assignment || leads);
            } else {
                // Skipped and unresolved words also occupy the program position, so subsequent
                // words are arguments.
                *runs = false;
            }
            *skip_next = false;
        }
    };
    while let Some(c) = chars.next() {
        match c {
            // Spaces and tabs end a word.
            ' ' | '\t' => finish(&mut word, &mut skip_next, &mut runs),
            // A newline, pipe, `&`, `;`, `(`, or backtick starts a new command, so the next word
            // names the program again.
            '\n' | '|' | '&' | ';' | '(' | '`' => {
                finish(&mut word, &mut skip_next, &mut runs);
                runs = true;
            }
            ')' => {
                finish(&mut word, &mut skip_next, &mut runs);
                // Text immediately following `$(…)` is part of the same word as the substitution
                // result, so the word's value is unknown.
                if chars
                    .peek()
                    .is_some_and(|n| !n.is_whitespace() && !"|&;()<>`".contains(*n))
                {
                    word = Some(None);
                }
            }
            // The input file after `<` still counts as a file the command references.
            '<' => finish(&mut word, &mut skip_next, &mut runs),
            // The word after `>` names the output target, so exclude it from files to read.
            '>' => {
                finish(&mut word, &mut skip_next, &mut runs);
                skip_next = true;
            }
            // A `#` at the start of a word begins a comment through the end of the line. The next
            // line starts a new command.
            '#' if word.is_none() => {
                for rest in chars.by_ref() {
                    if rest == '\n' {
                        runs = true;
                        break;
                    }
                }
            }
            // Take single-quoted text literally without expanding variables.
            '\'' => {
                // Start a word if none is in progress.
                let part = word.get_or_insert(Some(String::new()));
                for inner in chars.by_ref() {
                    if inner == '\'' {
                        break;
                    }
                    // Stop collecting text once the word's value is unknown.
                    if let Some(text) = part {
                        text.push(inner);
                    }
                }
            }
            // Inside double quotes, a backslash makes the next character literal and `$` expands a
            // variable. Take everything else literally.
            '"' => {
                let part = word.get_or_insert(Some(String::new()));
                while let Some(inner) = chars.next() {
                    match inner {
                        '"' => break,
                        '\\' => {
                            if let (Some(next), Some(text)) = (chars.next(), part.as_mut()) {
                                text.push(next);
                            }
                        }
                        '$' => expand_into(part, &mut chars, places),
                        _ => {
                            if let Some(text) = part {
                                text.push(inner);
                            }
                        }
                    }
                }
            }
            // Outside quotes, a backslash makes the next character literal. For example, `\ `
            // inserts a space into the word.
            '\\' => {
                let part = word.get_or_insert(Some(String::new()));
                if let (Some(next), Some(text)) = (chars.next(), part.as_mut()) {
                    text.push(next);
                }
            }
            // Outside quotes, `$` expands a variable.
            '$' => {
                let part = word.get_or_insert(Some(String::new()));
                expand_into(part, &mut chars, places);
            }
            // All other characters belong to the current word.
            _ => {
                let part = word.get_or_insert(Some(String::new()));
                if let Some(text) = part {
                    text.push(c);
                }
            }
        }
    }
    // Finish any word still in progress at the end of the command.
    finish(&mut word, &mut skip_next, &mut runs);
    words
}

/// Reads the variable after `$` and appends its value to `part`. Recognizes `$NAME`, `${NAME}`,
/// `${NAME-default}`, and `${NAME:-default}`. The last two use the variable's value when present.
/// Every variable Layerglass can expand has a value, so the defaults can be ignored. Skips the
/// whole word if a variable can't be resolved.
fn expand_into<I: Iterator<Item = char>>(
    part: &mut Reading,
    chars: &mut std::iter::Peekable<I>,
    places: &Places,
) {
    let mut name = String::new();
    // For `${…}`, read through `}`. Keep only the initial letters, digits, and `_` in the name and
    // discard the trailing `-default`.
    if chars.peek() == Some(&'{') {
        chars.next();
        // Stop recording the name at the first character outside it, such as `-` or `:`.
        let mut in_name = true;
        for c in chars.by_ref() {
            if c == '}' {
                break;
            }
            in_name &= c.is_ascii_alphanumeric() || c == '_';
            if in_name {
                name.push(c);
            }
        }
    } else {
        // In `$NAME`, the name consists of the letters, digits, and `_` immediately following the
        // dollar sign.
        while let Some(c) = chars.peek() {
            if !c.is_ascii_alphanumeric() && *c != '_' {
                break;
            }
            name.push(*c);
            chars.next();
        }
    }
    // Append the value if both the variable and the word so far are known. Otherwise mark the
    // entire word unknown.
    match (places.variable(&name), part.as_mut()) {
        (Some(value), Some(text)) => text.push_str(&value),
        _ => *part = None,
    }
}

/// Reads a word without a shell. Substitutes only `${name}` forms allowed by `fill` and leaves
/// everything else intact, including unbraced `$NAME`. Returns `None` to skip the word if a
/// required variable can't be expanded.
pub(super) fn exact_word(word: &str, places: &Places, fill: NoShell) -> Reading {
    let mut out = String::new();
    let mut rest = word;
    while let Some(at) = rest.find("${") {
        // Copy everything before `${` literally.
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        // Without a closing `}`, keep the rest as written.
        let Some(end) = after.find('}') else {
            out.push_str(&rest[at..]);
            return Some(out);
        };
        // Extract the name from `${NAME:-default}` or `${NAME-default}`.
        let name = after[..end].split([':', '-']).next().unwrap_or("");
        let filled = match fill {
            NoShell::Placeholders(names) => names.contains(&name),
            NoShell::Variables => true,
        };
        if filled {
            out.push_str(&places.variable(name)?);
        } else {
            // Keep the entire `${…}` expression as written when expansion is disabled for it.
            out.push_str(&rest[at..at + 2 + end + 1]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Returns the part of a word that might be a path, either the whole word or the value after
/// `--flag=` or `NAME=`. Only letters, digits, `_`, and `-` can precede the equals sign, so
/// `/a=b/c` stays intact.
pub(super) fn value_of(word: &str) -> &str {
    match word.split_once('=') {
        Some((before, after))
            if !before.is_empty()
                && before
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') =>
        {
            after
        }
        _ => word,
    }
}

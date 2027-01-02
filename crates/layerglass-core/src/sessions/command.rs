//! Formats commands that mention credential files for display. Arguments can contain text destined
//! for a file, so each command segment is checked separately. Segments with only filenames,
//! options, or search criteria as arguments appear unchanged. Others retain only program names,
//! options, and filenames. Input bodies supplied to commands are always masked.

use std::ops::Range;

use crate::redact::MASK;
use crate::sources::text;

/// Programs whose arguments are limited to filenames, options, or search criteria.
const HARMLESS: [&str; 34] = [
    "[", "basename", "cat", "cd", "chmod", "cmp", "cp", "cut", "diff", "dirname", "du", "file",
    "find", "grep", "head", "less", "ln", "ls", "mkdir", "mv", "nl", "pwd", "realpath", "rg", "rm",
    "shasum", "sleep", "sort", "stat", "tail", "test", "touch", "uniq", "wc",
];

/// Development tools can take arbitrary arguments. Except for listed Git subcommands, `harmless`
/// requires every word to be free of credential filenames, `$`, and `=`.
const TOOLS: [&str; 6] = ["cargo", "git", "make", "npm", "pnpm", "swift"];

/// Git subcommands that use credential files only by filename.
const GIT: [&str; 14] = [
    "add",
    "blame",
    "check-ignore",
    "checkout",
    "commit",
    "diff",
    "grep",
    "log",
    "ls-files",
    "mv",
    "restore",
    "rm",
    "show",
    "status",
];

/// Words followed by another command.
const BEFORE_A_COMMAND: [&str; 17] = [
    "{", "}", "if", "then", "else", "elif", "do", "while", "until", "time", "sudo", "env",
    "export", "xargs", "done", "fi", "!",
];

/// Returns a displayable version of a command that mentions a credential file, or `None` if it
/// doesn't mention one.
pub(crate) fn outline(command: &str) -> Option<String> {
    if !text::names_sensitive(command) {
        return None;
    }
    let shown = tokens(command)
        .filter(|t| is_shell(t))
        .map(|tokens| Output::new(command, false).written(&tokens));
    // If quotes are unmatched or this isn't a shell command, we can't distinguish the input body.
    // Show only the files mentioned.
    Some(shown.unwrap_or_else(|| {
        let names = text::sensitive_names(command);
        names.fold(MASK.to_owned(), |shown, name| shown + " " + name)
    }))
}

/// Summarizes hook commands for the tool to review. Keeps only the program, options, and script
/// path whether or not the command mentions a credential file. Returns `None` for unmatched quotes.
/// Programs in [`HARMLESS`] and [`TOOLS`] still appear unchanged under their respective conditions
/// so the reviewer can tell what a command like `npm run lint` checks.
pub(crate) fn summary(command: &str) -> Option<String> {
    tokens(command).map(|tokens| Output::new(command, true).written(&tokens))
}

/// Summarizes a program and arguments supplied as separate array elements. Quotes words as needed,
/// joins them into a command, and applies [`summary`].
pub(crate) fn program(words: &[String]) -> Option<String> {
    let quoted = words.iter().map(|word| {
        let simple = !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-+~=:@,%".contains(c));
        if simple {
            word.clone()
        } else {
            format!("'{}'", word.replace('\'', r"'\''"))
        }
    });
    summary(&quoted.collect::<Vec<_>>().join(" "))
}

/// The kind of word or symbol.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word {
        quoted: bool,
    },
    /// A pipe joins commands in an outline and separates them in a summary.
    Pipe,
    /// A redirection made up of `<` and `>` characters.
    Redirect,
    /// A segment boundary such as `;`, `&&`, parentheses, or a newline.
    Separator,
    /// The body supplied to a command with `<<`.
    Body,
}

/// A word or symbol in a command.
struct Token {
    kind: Kind,
    at: Range<usize>,
    /// The word's contents after removing quotes.
    word: String,
}

/// Splits a command into tokens using shell syntax. Returns `None` for unmatched quotes.
fn tokens(command: &str) -> Option<Vec<Token>> {
    let mut out: Vec<Token> = Vec::new();
    // Track pending body terminators and whether each allows indentation.
    let mut bodies: Vec<(String, bool)> = Vec::new();
    let mut at = 0;
    while let Some(c) = command[at..].chars().next() {
        let start = at;
        let (kind, word) = match c {
            // A newline after a pipe doesn't end the command.
            '\n' if out.last().is_some_and(|t| t.kind == Kind::Pipe) && bodies.is_empty() => {
                at += 1;
                continue;
            }
            '\n' => {
                at += 1;
                out.push(token(Kind::Separator, start..at));
                for (end, indented) in bodies.drain(..) {
                    let rest = &command[at..];
                    let mut length = 0;
                    for line in rest.split_inclusive('\n') {
                        length += line.len();
                        let line = line.trim_end_matches('\n');
                        if line == end || indented && line.trim_start_matches('\t') == end {
                            break;
                        }
                    }
                    let body = rest[..length].trim_end_matches('\n').len();
                    out.push(token(Kind::Body, at..at + body));
                    out.push(token(Kind::Separator, at + body..at + length));
                    at += length;
                }
                continue;
            }
            c if c.is_whitespace() => {
                at += c.len_utf8();
                continue;
            }
            '\\' if command[at..].starts_with("\\\n") => {
                at += 2;
                continue;
            }
            '#' => {
                at += command[at..].find('\n').unwrap_or(command.len() - at);
                continue;
            }
            '<' | '>' => {
                at += run(&command[at..], "<>&|");
                (Kind::Redirect, String::new())
            }
            '|' | '&' | ';' | '(' | ')' => {
                at += run(&command[at..], if c == '&' { "&>" } else { "|&;" }).max(1);
                let kind = match &command[start..at] {
                    "|" | "|&" => Kind::Pipe,
                    symbol if symbol.contains('>') => Kind::Redirect,
                    _ => Kind::Separator,
                };
                (kind, String::new())
            }
            _ => {
                let (length, word, quoted) = word(&command[at..])?;
                at += length;
                // The digit in `2>` belongs to the redirection.
                if !quoted
                    && length == 1
                    && c.is_ascii_digit()
                    && command[at..].starts_with(['<', '>'])
                {
                    at += run(&command[at..], "<>&|");
                    out.push(token(Kind::Redirect, start..at));
                    continue;
                }
                if out.last().is_some_and(|t| {
                    t.kind == Kind::Redirect && symbol(&command[t.at.clone()]) == "<<"
                }) {
                    let end = word.strip_prefix('-').filter(|_| c == '-');
                    bodies.push((end.unwrap_or(&word).to_owned(), end.is_some()));
                }
                (Kind::Word { quoted }, word)
            }
        };
        out.push(Token {
            kind,
            at: start..at,
            word,
        });
    }
    Some(out)
}

/// Records only the position of a symbol, which has no text content.
fn token(kind: Kind, at: Range<usize>) -> Token {
    Token {
        kind,
        at,
        word: String::new(),
    }
}

/// Strips leading digits from a redirection operator.
fn symbol(redirect: &str) -> &str {
    redirect.trim_start_matches(|c: char| c.is_ascii_digit())
}

/// Counts consecutive leading bytes that belong to `symbols`.
fn run(text: &str, symbols: &str) -> usize {
    text.find(|c| !symbols.contains(c)).unwrap_or(text.len())
}

/// Reads one word and returns its length, unquoted text, and whether it contained quotes.
fn word(text: &str) -> Option<(usize, String, bool)> {
    let (mut word, mut quoted) = (String::new(), false);
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => word.extend(chars.next().map(|(_, c)| c).filter(|c| *c != '\n')),
            '\'' | '"' => {
                // A backslash can escape a quote inside `$'…'` too.
                let escapes = c == '"' || word.ends_with('$');
                quoted = true;
                loop {
                    match chars.next()?.1 {
                        '\\' if escapes => word.push(chars.next()?.1),
                        inner if inner == c => break,
                        inner => word.push(inner),
                    }
                }
            }
            c if c.is_whitespace() || "|&;()<>".contains(c) => return Some((at, word, quoted)),
            _ => word.push(c),
        }
    }
    Some((text.len(), word, quoted))
}

/// Checks whether the first word looks like a program name, assignment, or shell syntax. Input such
/// as a patch doesn't fit this pattern.
fn is_shell(tokens: &[Token]) -> bool {
    tokens.iter().find_map(|t| match t.kind {
        Kind::Word { .. } => Some(starts_command(&t.word) || assigned(&t.word).is_some()),
        _ => None,
    }) == Some(true)
}

/// Output built one segment at a time, preserving the original whitespace and newlines between
/// words.
struct Output<'a> {
    command: &'a str,
    shown: String,
    /// How far the output has progressed through the original text.
    end: usize,
    /// Whether to preserve arguments that are script paths.
    scripts: bool,
}

impl<'a> Output<'a> {
    /// Starts writing at the beginning of the command.
    fn new(command: &'a str, scripts: bool) -> Self {
        Self {
            command,
            shown: String::new(),
            end: 0,
            scripts,
        }
    }

    /// Writes the entire command.
    fn written(mut self, tokens: &[Token]) -> String {
        // After a closing parenthesis, the original command's arguments continue.
        let mut starts = true;
        // For summaries, evaluate the two sides of a pipe separately so a `grep` after `jq` still
        // shows what it searches for.
        let scripts = self.scripts;
        let ends = |kind| kind == Kind::Separator || scripts && kind == Kind::Pipe;
        for part in tokens.split_inclusive(|t| ends(t.kind)) {
            self.part(part, starts);
            starts = part
                .last()
                .is_none_or(|t| &self.command[t.at.clone()] != ")");
        }
        self.shown.trim().to_owned()
    }

    /// Writes one segment as split by `written`. `starts` indicates whether it begins with a
    /// program name.
    fn part(&mut self, tokens: &[Token], mut starts: bool) {
        let harmless = starts && harmless(tokens);
        let mut redirect = "";
        for token in tokens {
            let raw = &self.command[token.at.clone()];
            match token.kind {
                Kind::Body => self.push(token, MASK),
                Kind::Word { quoted } => {
                    let after = std::mem::take(&mut redirect);
                    let shown = if after == "<<<" {
                        None
                    } else if harmless {
                        Some(raw.to_owned())
                    } else if self.scripts && script(&token.word) {
                        starts = false;
                        Some(token.word.clone())
                    } else if starts
                        && !quoted
                        && let Some(name) = assigned(&token.word)
                    {
                        Some(format!("{name}={MASK}"))
                    } else if std::mem::take(&mut starts) && !quoted && starts_command(&token.word)
                    {
                        starts = BEFORE_A_COMMAND.contains(&token.word.as_str());
                        Some(token.word.clone())
                    } else if after.is_empty() {
                        option(&token.word)
                    } else {
                        plain(&token.word).then(|| token.word.clone())
                    };
                    self.word(token, shown);
                }
                kind => {
                    starts |= kind == Kind::Pipe;
                    redirect = if kind == Kind::Redirect {
                        symbol(raw)
                    } else {
                        ""
                    };
                    self.push(token, raw);
                }
            }
        }
    }

    /// Writes the word if it's safe to display. Otherwise writes a mask and any credential files
    /// the word mentions.
    fn word(&mut self, token: &Token, shown: Option<String>) {
        if let Some(shown) = shown {
            return self.push(token, &shown);
        }
        let mut names = text::sensitive_names(&token.word).peekable();
        if plain(&token.word) && names.peek().is_some() {
            return self.push(token, &token.word);
        }
        self.push(token, MASK);
        for name in names {
            self.shown = format!("{} {name}", self.shown);
        }
    }

    /// Combines consecutive masks into one.
    fn push(&mut self, token: &Token, shown: &str) {
        let gap = &self.command[self.end..token.at.start];
        self.end = token.at.end;
        if shown == MASK && self.shown.ends_with(MASK) {
            return;
        }
        // Only whitespace, line continuations, and comments can separate two words. Omit the
        // comments.
        self.shown
            .push_str(if gap.contains('#') { " " } else { gap });
        self.shown.push_str(shown);
    }
}

/// Checks whether the entire segment can appear unchanged. This requires that no program take file
/// contents as arguments or write output to a credential file.
fn harmless(tokens: &[Token]) -> bool {
    let words = || {
        let words = tokens
            .iter()
            .filter(|t| matches!(t.kind, Kind::Word { .. }));
        words.map(|t| t.word.as_str())
    };
    let quiet = |word: &str| !text::names_sensitive(word) && !word.contains(['$', '=']);
    let tool = words().all(quiet);
    let git = words().next() == Some("git") && words().nth(1).is_some_and(|w| GIT.contains(&w));
    let (mut starts, mut written) = (true, false);
    let mut known = false;
    for token in tokens {
        match token.kind {
            Kind::Pipe => starts = true,
            Kind::Redirect => written = true,
            Kind::Word { quoted } => {
                let word = token.word.as_str();
                if std::mem::take(&mut starts) {
                    let listed = HARMLESS.contains(&word)
                        || BEFORE_A_COMMAND.contains(&word)
                        || TOOLS.contains(&word) && (tool || git);
                    if quoted || !listed {
                        return false;
                    }
                    starts = BEFORE_A_COMMAND.contains(&word);
                    known = true;
                }
                // Quoted text can contain another command.
                let nested =
                    word.contains("$(") || word.contains('`') || (quoted && word.contains('>'));
                let runs =
                    word.starts_with("-exec") || word.starts_with("-ok") || word.contains("printf");
                if nested || runs || (written && text::names_sensitive(word)) {
                    return false;
                }
            }
            Kind::Separator | Kind::Body => {}
        }
    }
    known
}

/// Checks whether the word looks like a program name or path, or signals that a command follows.
fn starts_command(word: &str) -> bool {
    let named = word.starts_with(|c: char| c.is_ascii_alphanumeric() || "./~_".contains(c));
    named && plain(word) || word == "[" || BEFORE_A_COMMAND.contains(&word)
}

/// Returns the variable name before the equals sign in an assignment.
fn assigned(word: &str) -> Option<&str> {
    let (name, _) = word.split_once('=')?;
    let named = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (named && name.starts_with(|c: char| !c.is_ascii_digit())).then_some(name)
}

/// Checks whether the word contains only characters common in paths and program names.
fn plain(word: &str) -> bool {
    word.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+~&".contains(c))
}

/// Checks for a likely script path, either by script extension or by a directory specified through
/// a variable, as in `$CLAUDE_PROJECT_DIR/bin/check`.
fn script(word: &str) -> bool {
    const EXTENSIONS: [&str; 10] = [
        "sh", "bash", "zsh", "py", "js", "mjs", "cjs", "ts", "rb", "pl",
    ];
    let inside = word.strip_prefix('$').and_then(|rest| {
        let (name, path) = match rest.strip_prefix('{') {
            Some(rest) => rest.split_once('}')?,
            None => rest.split_at(rest.find('/')?),
        };
        let named = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        (named && path.starts_with('/')).then_some(path)
    });
    let path = inside.unwrap_or(word);
    let extension = path.rsplit_once('.').map(|(_, extension)| extension);
    plain(path) && (inside.is_some() || extension.is_some_and(|e| EXTENSIONS.contains(&e)))
}

/// Keeps short flags of up to three ASCII letters, rejects forms such as `-pSECRET`, and masks long
/// option values after `=`.
fn option(word: &str) -> Option<String> {
    let name = word.strip_prefix('-')?;
    let Some(long) = name.strip_prefix('-') else {
        let short = name.len() <= 3 && name.chars().all(|c| c.is_ascii_alphabetic());
        return short.then(|| word.to_owned());
    };
    let (name, value) = long
        .split_once('=')
        .map_or((long, None), |(name, _)| (name, Some(MASK)));
    let named = name.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    named.then(|| value.map_or_else(|| word.to_owned(), |value| format!("--{name}={value}")))
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/command.rs"]
mod tests;

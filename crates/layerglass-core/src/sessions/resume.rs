//! Builds the text of a command to resume a session in a terminal. The user copies and runs it.

use std::path::{Path, PathBuf};

/// The setup that stores the session.
#[derive(Clone)]
pub(crate) struct Place {
    pub home: PathBuf,
    /// The session is in the tool's default location, so resuming it requires no explicit location.
    pub default: bool,
    /// An environment variable in a shell configuration file directs the tool elsewhere.
    pub redirected: bool,
    /// A client that can run in a terminal is installed.
    pub terminal: bool,
}

/// How a tool resumes a session by ID.
pub(crate) struct Resume<'a> {
    /// The program name and arguments that precede the ID.
    pub command: &'static str,
    pub id: &'a str,
    /// The environment variable that specifies the configuration directory. Tools without one can
    /// resume sessions only in the default location.
    pub home: Option<&'static str>,
}

impl Resume<'_> {
    /// Builds a complete one-line command. Changes to the session folder first because some tools
    /// look for sessions only in the original project.
    pub fn line(&self, place: &Place, folder: Option<&Path>) -> Option<String> {
        if !place.terminal {
            return None;
        }
        let mut line = String::new();
        if let Some(folder) = folder {
            line += &format!("cd {} && ", word(folder.to_str()?)?);
        }
        if !place.default {
            line += &format!("{}={} ", self.home?, word(place.home.to_str()?)?);
        } else if place.redirected
            && let Some(variable) = self.home
        {
            // Setting the variable to the default location can differ from leaving it unset. For
            // example, Claude Code switches to a different .claude.json.
            line += &format!("env -u {variable} ");
        }
        line += &format!("{} {}", self.command, word(self.id)?);
        // Omit the command if masking any part would make it unusable.
        (crate::redact::mask(&line) == line).then_some(line)
    }
}

/// Formats a single shell word. Rejects leading `-` because the shell command could treat the word
/// as an option. Also rejects control characters that could alter the command.
fn word(text: &str) -> Option<String> {
    if text.is_empty() || text.starts_with('-') || text.contains(char::is_control) {
        return None;
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-:@+,".contains(c);
    Some(if text.chars().all(plain) {
        text.into()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    })
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/resume.rs"]
mod tests;

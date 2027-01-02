//! Finds a tool's setups in the default folder, locations specified in shell files, and folders the
//! user added in Layerglass settings. Scans shell files for assignments without executing them.
//! Shell files aren't part of the tool's configuration, so they don't appear in the list. Two
//! helpers shared by both tools when assembling setups find the first item defined by each file and
//! items that differ when read in a project. The `mod.rs` files and project readers in
//! `tools/claude/` and `tools/codex/` call these functions. The "Source files" table is in
//! `all_files.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::fs::paths::{self, Roots};
use crate::model::{FileState, Item, Kind, SetupHow, ToolStatus};
use crate::sources::text;

/// Files in the home folder that zsh and bash read for login or interactive shells.
const SHELL_FILES: [&str; 6] = [
    ".zshenv",
    ".zprofile",
    ".zshrc",
    ".bash_profile",
    ".bashrc",
    ".profile",
];

/// Returns the paths of these shell files. The scan watches them because they can specify the
/// tool's folder.
pub(crate) fn shell_files(roots: &Roots) -> impl Iterator<Item = PathBuf> {
    SHELL_FILES.iter().map(|name| roots.home.join(name))
}

/// One setup for a tool, including its folder and how it was found.
pub(crate) struct Found {
    /// The setup's folder, such as `~/.claude`.
    pub home: PathBuf,
    /// How the setup was found, via the default location, a shell file variable, or manual
    /// registration.
    pub how: SetupHow,
}

/// Lists all setups for a tool, starting with the default folder. Counts each folder once
/// regardless of how many paths lead to it. Omits a missing default folder if there are
/// alternatives but keeps it if it's the only one. `default` is the default folder, and `variable`
/// is the environment variable that relocates it (`CLAUDE_CONFIG_DIR` or `CODEX_HOME`).
/// `is_for_this_tool` checks whether a manually added folder belongs to this tool. `fn(&Path) ->
/// bool` is a plain function type. The second result indicates whether path resolution failed for
/// any folder from a shell file or any matching manually added folder.
pub(crate) fn find(
    roots: &Roots,
    default: PathBuf,
    variable: &str,
    is_for_this_tool: fn(&Path) -> bool,
) -> (Vec<Found>, bool) {
    let mut out = vec![Found {
        home: default,
        how: SetupHow::Default,
    }];
    // Track real locations so different names for the same folder count only once.
    let mut seen = vec![real(&out[0].home)];
    let mut unreadable = false;
    let from_shell = from_shell_files(roots, variable);
    // Keep only manually added folders that belong to this tool.
    let added = roots
        .added
        .iter()
        .filter(|folder| is_for_this_tool(folder))
        .map(|folder| (folder.clone(), SetupHow::Added));
    // Check folders from shell files before manually added ones. Include only existing folders we
    // haven't seen yet.
    for (home, how) in from_shell.into_iter().chain(added) {
        let Ok(place) = paths::try_follow(&home) else {
            unreadable = true;
            continue;
        };
        if crate::fs::disk::look(&place) == crate::fs::disk::Seen::Dir && !seen.contains(&place) {
            seen.push(place);
            out.push(Found { home, how });
        }
    }
    if out.len() > 1 && paths::real_dir(&out[0].home).is_none() {
        out.remove(0);
    }
    (out, unreadable)
}

/// Distinguishes an installation, leftover configuration, absence, and read failures based on the
/// read-only scan. `global` is the separate file Claude Code uses with its default configuration.
pub(crate) fn status(
    version: Option<&str>,
    found: &[Found],
    global: Option<&Path>,
    unreadable: bool,
) -> ToolStatus {
    if version.is_some() {
        ToolStatus::Installed
    } else if found
        .iter()
        .any(|setup| paths::real_dir(&setup.home).is_some())
    {
        ToolStatus::ConfigurationOnly
    } else if global.is_some_and(|file| paths::real_file(file).is_some()) {
        ToolStatus::GlobalRecordOnly
    } else if unreadable
        || found
            .iter()
            .map(|setup| setup.home.as_path())
            .chain(global)
            .any(|path| {
                !paths::try_follow(path).is_ok_and(|real| {
                    crate::fs::disk::look(&real) == crate::fs::disk::Seen::Missing
                })
            })
    {
        ToolStatus::Unreadable
    } else {
        ToolStatus::NotFound
    }
}

/// Checks whether two paths lead to the same folder after resolving symbolic links. The app
/// interface uses this to locate a manually added folder for removal.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    real(a) == real(b)
}

/// Resolves the destination of a path so two names for the same folder count once. Falls back to
/// the path itself for network locations or too many links.
pub(crate) fn real(path: &Path) -> PathBuf {
    paths::follow(path).unwrap_or_else(|| path.to_path_buf())
}

/// Finds every location assigned to this variable in shell files, as in `export
/// CLAUDE_CONFIG_DIR=~/.claude-glm` or an alias that sets it when launching the tool. Reads
/// assignments without running anything. Each result records which file set it.
fn from_shell_files(roots: &Roots, variable: &str) -> Vec<(PathBuf, SetupHow)> {
    // Match `variable=value` at the start of a line or after whitespace, `;`, a quote, `&`, `|`, or
    // `(`. This covers `export X=`, `alias c='X=… claude'`, and `a && X=…`. The value can be
    // double-quoted, single-quoted, or unquoted up to whitespace, `;`, a quote, `&`, `|`, or `)`.
    // The fixed variable name contains no regex metacharacters, so insert it directly.
    let Ok(setting) = Regex::new(&format!(
        r#"(?:^|[\s;'"&|(]){variable}=("[^"]*"|'[^']*'|[^\s;'"&|)]+)"#
    )) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for name in SHELL_FILES {
        let read = text::read(&roots.home.join(name));
        if read.state != FileState::Text {
            continue;
        }
        for line in read.text.lines() {
            // Strip comments first so assignments inside them don't count.
            for caps in setting.captures_iter(without_comment(line)) {
                // Group 1 holds the value. Skip it if the folder can't be determined.
                let Some(path) = caps
                    .get(1)
                    .and_then(|value| folder_of(value.as_str(), roots))
                else {
                    continue;
                };
                out.push((
                    path,
                    SetupHow::Shell {
                        file: format!("~/{name}"),
                        variable: variable.to_owned(),
                    },
                ));
            }
        }
    }
    out
}

/// Returns the line without its comment. A comment starts at an unquoted `#` that begins a word,
/// either at the start of the line or after whitespace.
fn without_comment(line: &str) -> &str {
    // The currently open quote.
    let mut quote = None;
    // Treat the previous character as a space initially so a leading `#` also counts.
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match quote {
            // A matching quote closes the quoted section.
            Some(open) if c == open => quote = None,
            // Ignore potential comment markers inside quotes.
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return &line[..at],
            None => {}
        }
        before = c;
    }
    line
}

/// Resolves an absolute folder path from a shell assignment. Expands a leading `~/` only when
/// unquoted and a leading `$HOME/` or `${HOME}/` unless single-quoted. Rejects unresolved variables
/// outside single quotes.
fn folder_of(value: &str, roots: &Roots) -> Option<PathBuf> {
    let single = value.starts_with('\'');
    let double = value.starts_with('"');
    let bare = value.trim_matches(['"', '\'']);
    // Single quotes prevent expansion. Double quotes also preserve a literal tilde.
    let from_home = if single {
        None
    } else {
        ["$HOME/", "${HOME}/"]
            .iter()
            .chain(if double { None } else { Some(&"~/") })
            .find_map(|start| bare.strip_prefix(start))
    };
    let path = match from_home {
        Some(rest) => roots.home.join(rest),
        None => PathBuf::from(bare),
    };
    // A remaining `$` indicates an unknown variable unless it's inside single quotes, where it's
    // literal.
    let unknown = !single && path.to_string_lossy().contains('$');
    (path.is_absolute() && !unknown).then(|| paths::normalize(&path))
}

/// Maps each file ID to the ID of the first item defined in that file. The plugin folder tree uses
/// this to show the kind beside each file.
pub(crate) fn defined_by_file(kinds: &[Kind]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for item in kinds.iter().flat_map(|k| &k.items) {
        // Keep the first entry if one is already present.
        out.entry(item.file.clone())
            .or_insert_with(|| item.id.clone());
    }
    out
}

/// Applies project rules to each global item and returns copies of the items whose contents
/// changed.
pub(crate) fn restated(items: &[Item], mut change: impl FnMut(&mut Item) -> bool) -> Vec<Item> {
    items
        .iter()
        .filter_map(|item| {
            let mut here = item.clone();
            change(&mut here).then_some(here)
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/unit/reading/setups.rs"]
mod tests;

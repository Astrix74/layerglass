//! Finds local files in commands and registers references the user can open from each item. The
//! caller supplies variable names, placeholders, and the base for relative paths.

/// Command words split and expanded according to shell rules or read as passed directly without a
/// shell.
mod shell;
#[cfg(test)]
#[path = "../../../tests/unit/reading/command.rs"]
mod tests;

use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::model::{FileState, ReferenceProblem, Use, UseHow, UseState, Written};
use crate::reading::Builder;
use crate::redact;
use crate::sources::{
    Registered,
    resource::{ReadPolicy, Source},
    text,
};
use shell::{Word, exact_word, shell_words, value_of};

/// Stop scanning command words after this many references, including unresolved ones.
const MAX_PATHS: usize = 16;

/// Limit distinct path and role pairs so a long script doesn't trigger a disk lookup for every word
/// that resembles a path. A program and an argument count separately.
const MAX_LOOKUPS: usize = 64;

/// Known directories a command can reference.
#[derive(Clone, Copy)]
pub(crate) enum Base {
    Project,
    Config,
    Plugin,
    Data,
    File,
    FileParent,
}

/// Execution rules for a class of commands. By default, the program and arguments pass through
/// directly and relative paths aren't inferred.
#[derive(Default)]
pub(crate) struct Rule {
    pub shell: bool,
    pub relative_to: Option<Base>,
    pub variables: &'static [(&'static str, Base)],
    pub cwd: &'static [&'static str],
    /// Whether the working directory field accepts paths starting with the home folder.
    pub home_cwd: bool,
    /// Whether explicit relative paths in the program are resolved before setting the working
    /// directory.
    pub resolve_program: bool,
    /// Whether argument paths starting with ./ are also resolved before setting the working
    /// directory.
    pub resolve_args: bool,
    /// Whether the setting itself maps keys to multiple commands.
    pub each: bool,
    pub credential: bool,
}

/// Directories known for a command. Relative paths can't be resolved without a known base.
pub(crate) struct Places<'a> {
    pub roots: &'a Roots,
    /// Commands registered for a tool inherit the access scope of the file that declares them.
    pub source: Option<(&'a str, Option<PathBuf>)>,
    pub relative_to: Option<PathBuf>,
    pub variables: Vec<(&'static str, Option<PathBuf>)>,
}

impl<'a> Places<'a> {
    /// Records the real project directory for native project declarations. Personal and plugin
    /// commands retain their usual read behavior.
    pub(crate) fn project_source(
        source: crate::model::Source,
        file: &'a str,
        b: &Builder,
    ) -> Option<(&'a str, Option<PathBuf>)> {
        matches!(
            source,
            crate::model::Source::Project | crate::model::Source::Local
        )
        .then(|| (file, b.project_dir.as_deref().and_then(paths::real_dir)))
    }

    /// Checks whether the declaration was registered through the tool manifest. Only those
    /// declarations use the adapter's command syntax.
    fn registered(&self, b: &Builder) -> bool {
        self.source.as_ref().is_some_and(|(file, _)| {
            b.entries
                .get(*file)
                .is_some_and(|entry| entry.source.registered_scope().is_some())
        })
    }

    /// Checks the actual boundaries of the project and declaration layer. Paths under a native
    /// tool's own configuration directory follow the link rules for personal configuration.
    fn boundary(
        &self,
        b: &Builder,
        path: &Path,
        real: &Path,
    ) -> Result<Option<PathBuf>, ReferenceProblem> {
        let Some((file, root)) = &self.source else {
            return Ok(None);
        };
        let outside = ReferenceProblem::OutsideScope;
        if root.as_ref().is_some_and(|root| real.starts_with(root)) {
            return Ok(root.clone());
        }
        if self.registered(b) {
            return root.is_none().then_some(None).ok_or(outside);
        }
        if !b.config_dir.as_os_str().is_empty() && path.starts_with(&b.config_dir) {
            return Ok(None);
        }
        let declaration = b
            .entries
            .get(*file)
            .and_then(|e| e.source.disk_path())
            .ok_or(outside)?;
        let folder = declaration.parent().ok_or(outside)?;
        // Use the parent of a configuration subdirectory as the declaration layer. For a hidden
        // file directly in the project root, use only its containing directory.
        let hidden = |p: &Path| {
            p.file_name()
                .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."))
        };
        let layer = if hidden(folder) && !hidden(declaration) {
            folder.parent().ok_or(outside)?
        } else {
            folder
        };
        let layer = paths::real_dir(layer).ok_or(outside)?;
        if !real.starts_with(&layer) || crate::sources::home_or_ancestor(&self.roots.home, &layer) {
            return Err(outside);
        }
        Ok(Some(layer))
    }

    /// Substitutes directory placeholders supplied by the caller, then resolves the working
    /// directory relative to the base the tool specifies.
    pub(crate) fn directory(&self, value: &str, home: bool) -> Option<PathBuf> {
        let text = exact_word(value, self, NoShell::Variables)?;
        if text.is_empty()
            || text.contains(['$', '{', '}'])
            || text.contains(redact::MASK)
            || paths::has_parent_component(Path::new(&text))
        {
            return None;
        }
        let path = Path::new(&text);
        if let Ok(rest) = path.strip_prefix("~") {
            return home.then(|| self.roots.home.join(rest));
        }
        Some(if path.is_absolute() {
            path.to_owned()
        } else {
            self.relative_to.as_ref()?.join(path)
        })
    }

    /// Looks up a directory by variable name without the dollar sign or braces. Doesn't read the
    /// process environment.
    fn variable(&self, name: &str) -> Option<String> {
        let (_, path) = self.variables.iter().find(|(key, _)| *key == name)?;
        Some(path.as_ref()?.to_string_lossy().into_owned())
    }
}

/// Which variables expand when no shell processes the words.
#[derive(Clone, Copy)]
pub(crate) enum NoShell {
    /// Expands only placeholders with these names. Other variables stay as written.
    Placeholders(&'static [&'static str]),
    /// Expands all braced variables, including forms with default values.
    Variables,
}

/// Extracts a path from a word or option value. Only a shell expands the home folder. Relative
/// paths containing a slash resolve against the command's base.
fn path_in(value: &str, places: &Places, shell: bool) -> Option<PathBuf> {
    // With `filter(|_| shell)`, a leading `~/` denotes the home folder only in a shell.
    let path = if let Some(rest) = value.strip_prefix("~/").filter(|_| shell) {
        places.roots.home.join(rest)
    } else if value.starts_with('/') {
        PathBuf::from(value)
    } else if let Some(dir) = places
        .relative_to
        .as_ref()
        .filter(|_| value.contains('/') && !value.contains("://"))
    {
        dir.join(value)
    } else {
        return None;
    };
    Some(paths::normalize(&path))
}

/// Lists shell references in written order, counting a path used as both program and argument once
/// per role. `places` defines variables and `b` registers the files found.
pub(crate) fn uses_in_shell(command: &str, places: &Places, b: &mut Builder) -> Vec<Use> {
    let words = shell_words(command, places);
    let single = !command.contains([
        '\n', '\r', ';', '&', '|', '<', '>', '`', '(', ')', '*', '?', '[', ']',
    ]) && command.matches('"').count().is_multiple_of(2)
        && command.matches('\'').count().is_multiple_of(2);
    let simple =
        single && !command.contains('$') && words.iter().filter(|word| word.runs).count() == 1;
    let mut uses = uses_of_words(words, places, true, simple, b);
    if single && !places.registered(b) {
        // For a single invocation, recognize common uses of variables in program or script paths.
        // For other shell commands, show only recognized references.
        let operands: Vec<_> = command.split_ascii_whitespace().take(2).collect();
        append_runtime_path(&operands, &mut uses);
    }
    uses
}

/// Finds files referenced by commands that generate credentials, such as `apiKeyHelper` and
/// commands that produce request headers. Marks them as `Credential` so the interface opens them
/// only on a click and excludes their text from search. Also masks secrets in paths before display.
pub(crate) fn credential_uses(
    command: &str,
    args: Option<&[String]>,
    places: &Places,
    b: &mut Builder,
) -> Vec<Use> {
    let uses = if let Some(args) = args {
        let words = std::iter::once(command.to_owned())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>();
        uses_in_exact(&words, NoShell::Placeholders(&[]), places, b)
    } else {
        uses_of_words(shell_words(command, places), places, true, false, b)
    };
    uses.into_iter()
        .map(|found| {
            if let Some(file) = &found.file {
                b.set_credential(file);
            }
            Use {
                how: UseHow::Credential,
                text: redact::mask(&found.text),
                ..found
            }
        })
        .collect()
}

/// Finds files referenced when the system receives the program and arguments directly without a
/// shell. The first entry in `words` is the program and the rest are arguments. `fill` specifies
/// which variables expand. Skips words containing variables with unknown values.
pub(crate) fn uses_in_exact(
    words: &[String],
    fill: NoShell,
    places: &Places,
    b: &mut Builder,
) -> Vec<Use> {
    // Keep showing ordinary references when evidence about variable expansion and the first operand
    // is incomplete.
    let simple = words.iter().take(2).all(|word| !word.contains('$'));
    let operands: Vec<_> = words.iter().take(2).map(String::as_str).collect();
    let words = words
        .iter()
        .enumerate()
        .filter_map(|(i, word)| {
            Some(Word {
                // Don't use words with unresolved variables to locate files.
                text: exact_word(word, places, fill)?,
                // The first word is the program to run.
                runs: i == 0,
            })
        })
        .collect();
    let mut uses = uses_of_words(words, places, false, simple, b);
    if !places.registered(b) {
        append_runtime_path(&operands, &mut uses);
    }
    uses
}

/// Preserves evidence of variables in the program itself or its first script operand. Doesn't query
/// the runtime environment or probe alternative paths.
fn runtime_path(operands: &[&str]) -> Option<Use> {
    let program = operands.first()?.trim_matches(['"', '\'']);
    let (how, word) = if program.contains('$') && !program.contains('=') {
        (UseHow::Run, program)
    } else if accepts_script(program) {
        (UseHow::Argument, operands.get(1)?.trim_matches(['"', '\'']))
    } else {
        return None;
    };
    (word.contains('$') && !word.starts_with('-')).then(|| unavailable(how, word))
}

/// Preserves the masked form of a required path for the detail view when the path may depend on the
/// runtime environment.
fn unavailable(how: UseHow, word: &str) -> Use {
    Use {
        how,
        text: redact::mask(word),
        state: UseState::Unavailable,
        item: None,
        file: None,
        problem: Some(ReferenceProblem::Unavailable),
        written: None,
    }
}

/// Reuses the reference to a local file already found for the same required position.
fn append_runtime_path(operands: &[&str], uses: &mut Vec<Use>) {
    if let Some(pending) = runtime_path(operands)
        && !uses
            .iter()
            .any(|used| used.how == pending.how && used.state == UseState::Found)
    {
        uses.push(pending);
    }
}

/// Locates reported problems at the command field or the first script argument. In shell syntax
/// both share a single declaration.
pub(crate) fn locate(uses: &mut [Use], command: &Written, script: Option<&Written>) {
    for used in uses.iter_mut().filter(|used| used.problem.is_some()) {
        let at = if used.how == UseHow::Argument {
            script.unwrap_or(command)
        } else {
            command
        };
        used.written = Some(at.clone());
    }
}

/// These interpreters treat the first operand as a script when invoked without options.
fn accepts_script(program: &str) -> bool {
    script_runner(program).is_some()
}

/// Identifies interpreters whose first operand can be confirmed as a local entry point, based on
/// the Python command line and Node's Program entry point.
fn script_runner(program: &str) -> Option<&str> {
    Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| matches!(*name, "python3" | "node" | "sh" | "bash" | "zsh"))
}

/// Checks each word as a possible path. `shell` determines whether `~/` denotes the home folder.
/// Stops after `MAX_PATHS` references or `MAX_LOOKUPS` distinct path and role pairs.
fn uses_of_words(
    words: Vec<Word>,
    places: &Places,
    shell: bool,
    simple: bool,
    b: &mut Builder,
) -> Vec<Use> {
    // Merge identical path and use pairs. Keep both relationships when the same file serves as a
    // program and an argument.
    let mut seen = Vec::new();
    let mut out = Vec::new();
    let runner = words
        .first()
        .filter(|word| simple && word.runs)
        .and_then(|word| script_runner(&word.text))
        .map(str::to_owned);
    for (index, word) in words.into_iter().enumerate() {
        if out.len() >= MAX_PATHS || seen.len() >= MAX_LOOKUPS {
            break;
        }
        let value = value_of(&word.text);
        if places.registered(b)
            && (value.contains(['$', '{', '}'])
                || value.contains(redact::MASK)
                || !shell && value.starts_with("~/")
                || paths::has_parent_component(Path::new(value)))
        {
            continue;
        }
        let script_file = runner.is_some()
            && index == 1
            && value == word.text
            && !value.is_empty()
            && !value.starts_with('-');
        let required = simple && (index == 0 && word.runs || script_file);
        let how = if word.runs {
            UseHow::Run
        } else {
            UseHow::Argument
        };
        let Some(path) = path_in(value, places, shell).or_else(|| {
            script_file
                .then_some(places.relative_to.as_ref())
                .flatten()
                .filter(|_| !value.is_empty() && !value.contains(':'))
                .map(|dir| paths::normalize(&dir.join(value)))
        }) else {
            if !places.registered(b)
                && required
                && (script_file || value.contains('/'))
                && !value.is_empty()
                && means_a_file(Path::new(value), value, true)
            {
                out.push(unavailable(how, value));
            }
            continue;
        };
        if seen.contains(&(path.clone(), word.runs)) {
            continue;
        }
        seen.push((path.clone(), word.runs));
        // Don't collapse `..` before resolving symbolic links. Never look up masked text as a real
        // path.
        if (required || places.source.is_some())
            && (value.contains(redact::MASK) || paths::has_parent_component(Path::new(value)))
        {
            out.push(unavailable(how, value));
            continue;
        }
        out.extend(found_file(
            &path,
            value,
            word.runs,
            required,
            runner.as_deref().filter(|_| script_file),
            places,
            b,
        ));
    }
    out
}

/// Determines whether to mark an unresolved path as missing. A program path or an argument with a
/// file extension can refer to a file. Ordinary spaces can be part of a filename because shell
/// quoting, escapes, and argument array boundaries have already been handled. Skips control
/// characters, wildcards, lists, and directory paths ending in a slash.
fn means_a_file(path: &Path, value: &str, runs: bool) -> bool {
    let plain = !value.ends_with('/')
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '[' | ']' | '{' | '}' | ','));
    plain && (runs || path.extension().is_some())
}

/// Registers files referenced by a command, skipping binaries and reporting network paths without
/// probing them. Missing files and broken links count as `Missing` when the path looks like a file
/// reference. A directory or device counts as `Missing` only for a confirmed required file.
/// Possible alternative entry points yield `Unavailable` instead.
fn found_file(
    path: &Path,
    value: &str,
    runs: bool,
    required: bool,
    runner: Option<&str>,
    places: &Places,
    b: &mut Builder,
) -> Option<Use> {
    // The display path, such as `~/…`.
    let text = places.roots.display(path);
    let text = if places.source.is_some() {
        redact::mask(&text)
    } else {
        text
    };
    // Build a `Use` from the status and file.
    let at = |state, file, problem| Use {
        how: if runs { UseHow::Run } else { UseHow::Argument },
        text: text.clone(),
        state,
        item: None,
        file,
        problem,
        written: None,
    };
    let blocked = || {
        at(
            UseState::Unavailable,
            None,
            Some(ReferenceProblem::Unavailable),
        )
    };
    if places.source.is_some() && crate::sources::private(path) {
        return Some(blocked());
    }
    let real = match paths::reference_file(path) {
        Ok(real) => real,
        Err((problem, missing)) => {
            let confirmed = required && means_a_file(path, value, runs || required);
            if confirmed && has_other_entry(path, problem, runner) {
                return Some(at(
                    UseState::Unavailable,
                    None,
                    Some(ReferenceProblem::Unavailable),
                ));
            }
            if confirmed
                && matches!(
                    problem,
                    ReferenceProblem::Missing
                        | ReferenceProblem::BrokenLink
                        | ReferenceProblem::WrongType
                )
            {
                b.watch_reference(path);
                if let Some(target) = missing.filter(|target| target != path) {
                    b.watch_reference(&target);
                }
            }
            let state = match problem {
                ReferenceProblem::Network => UseState::Network,
                ReferenceProblem::Missing | ReferenceProblem::BrokenLink
                    if means_a_file(path, value, runs || confirmed) =>
                {
                    UseState::Missing
                }
                ReferenceProblem::WrongType if confirmed => UseState::Missing,
                ReferenceProblem::Unavailable if confirmed => UseState::Unavailable,
                _ => return None,
            };
            return Some(at(state, None, confirmed.then_some(problem)));
        }
    };
    let boundary = match places.boundary(b, path, &real) {
        Ok(root) => root,
        Err(problem) => return Some(at(UseState::Unavailable, None, Some(problem))),
    };
    let source = if let Some((file, _)) = &places.source
        && let Some(scope) = b.entries.get(*file)?.source.registered_scope()
    {
        let Some(entry) = Registered::command(path, &real) else {
            return Some(blocked());
        };
        Some(Source::Disk {
            path: path.to_owned(),
            policy: ReadPolicy::Registered(scope.to_owned(), Some(Box::new(entry))),
        })
    } else {
        None
    };
    if required {
        b.watch_reference(path);
        if real != path {
            b.watch_reference(&real);
        }
    }
    // A NUL byte near the start indicates a binary program, so skip it when looking for text.
    if text::starts_binary(&real) {
        return None;
    }
    let file = match (source, boundary) {
        (Some(source), _) => b.source(source, None, false),
        (None, Some(root)) => b.folder_file(path, &root)?,
        (None, None) => b.file(path),
    };
    if required && b.file_state(&file) == Some(FileState::Unreadable) {
        return Some(at(
            UseState::Unavailable,
            Some(file),
            Some(ReferenceProblem::Unavailable),
        ));
    }
    Some(at(UseState::Found, Some(file), None))
}

/// Python and Node support directory entry points. Node also tries .js, .json, and .node when
/// resolving modules, so these remain possible targets. See
/// <https://docs.python.org/3/using/cmdline.html#interface-options> and
/// <https://nodejs.org/api/modules.html#all-together>.
fn has_other_entry(path: &Path, problem: ReferenceProblem, runner: Option<&str>) -> bool {
    if problem == ReferenceProblem::WrongType && matches!(runner, Some("python3" | "node")) {
        return paths::real_dir(path).is_some();
    }
    runner == Some("node")
        && matches!(
            problem,
            ReferenceProblem::Missing | ReferenceProblem::BrokenLink
        )
        && [".js", ".json", ".node"].iter().any(|suffix| {
            let mut candidate = path.as_os_str().to_owned();
            candidate.push(suffix);
            !matches!(
                paths::reference_file(Path::new(&candidate)),
                Err((
                    ReferenceProblem::Missing
                        | ReferenceProblem::BrokenLink
                        | ReferenceProblem::WrongType,
                    _
                ))
            )
        })
}

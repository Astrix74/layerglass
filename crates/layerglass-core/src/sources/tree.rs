//! Each tool supplies traversal rules for its extension directories. Traversal stays within the
//! original grant. Tools can't disable budgets or link checks.
use super::registration::{SKILL, private_path};
use super::{Discovery, ENTRY_LIMIT, MAX_DEPTH, ReferenceProblem};
use crate::model::declaration::{Category, Scope};
use crate::{fs::disk, fs::paths};
use std::path::{Path, PathBuf};

/// When a fixed prefix points to a missing directory, the tool can accept an empty result or report
/// incomplete coverage.
pub(crate) enum MissingDirectory {
    Ignore,
    Incomplete,
}

/// Starts traversal at the pattern's fixed prefix and enters only directories that could match.
pub(crate) struct Pattern {
    pub start: PathBuf,
    recursive: bool,
    pub depth: usize,
}

impl Pattern {
    /// A double asterisk allows recursion. Other patterns use the remaining directory depth. Both
    /// obey the scan depth limit.
    pub(crate) fn new(start: PathBuf, pattern: &Path) -> Self {
        let rest = pattern.strip_prefix(&start).unwrap_or(Path::new(""));
        let recursive = rest.components().any(|part| part.as_os_str() == "**");
        let depth = if recursive {
            MAX_DEPTH
        } else {
            rest.components().count().saturating_sub(1).min(MAX_DEPTH)
        };
        Self {
            start,
            recursive,
            depth,
        }
    }

    /// Charges each directory entry against the scan budget. Discards partial results if the budget
    /// runs out so enumeration order can't determine which instructions take effect.
    pub(crate) fn files(
        self,
        scan: &mut Discovery<'_>,
        missing: MissingDirectory,
        accepts: impl Fn(&Path) -> bool,
        matches: impl Fn(&mut Discovery<'_>, &Path, disk::Seen) -> bool,
    ) -> Vec<PathBuf> {
        let mut pending = vec![(self.start, 0)];
        let mut found = vec![];
        while let Some((dir, depth)) = pending.pop() {
            if paths::real_dir(&dir).is_none_or(|real| real != dir) {
                if matches!(missing, MissingDirectory::Incomplete) || !paths::missing(&dir) {
                    scan.catalog.incomplete = true;
                }
                continue;
            }
            let Ok(entries) = disk::read_dir(&dir) else {
                scan.catalog.incomplete = true;
                continue;
            };
            for name in entries {
                if scan.remaining == 0 {
                    scan.catalog.incomplete = true;
                    return vec![];
                }
                scan.remaining -= 1;
                let Ok(name) = name else {
                    scan.catalog.incomplete = true;
                    continue;
                };
                let path = dir.join(name);
                if !accepts(&path) {
                    continue;
                }
                match disk::look(&path) {
                    disk::Seen::Dir if depth < self.depth => pending.push((path, depth + 1)),
                    disk::Seen::Dir => scan.catalog.incomplete |= self.recursive,
                    disk::Seen::Unavailable => scan.catalog.incomplete = true,
                    seen => {
                        if matches(scan, &path, seen) {
                            found.push(path);
                        }
                    }
                }
            }
        }
        found
    }
}

/// How a package entry affects traversal of subdirectories. The callback runs only for a matching
/// entry that can be registered.
pub(crate) struct Package {
    pub marker: &'static str,
    /// Checks the package header using the newly registered ID to decide whether to continue
    /// scanning other files and subdirectories.
    pub descend: fn(&mut Discovery<'_>, usize) -> bool,
}

/// Measures depth from the requested source root. Files directly under that root are at depth zero
/// and count as flat files.
pub(crate) struct TreeRules<'a> {
    /// Full filenames or suffixes starting with a dot. Multiple suffixes share a single traversal.
    pub patterns: &'a [&'a str],
    /// Whether to ignore ASCII case in extensions, following the native loader.
    pub ignore_case: bool,
    /// Restricts depth, version directories, and entry layout after a filename matches.
    pub accepts: fn(&Path, usize) -> bool,
    /// An explicit depth limit stops descent without a warning. If omitted, crossing the safety
    /// limit marks coverage as incomplete.
    pub max_depth: Option<usize>,
    pub hidden: bool,
    pub skip: &'a [&'a str],
    /// Whether to check for direct package entries even in directories excluded from recursion.
    pub probe_skipped: bool,
    /// The stopping condition when a package entry is present. Traversal continues normally if
    /// absent.
    pub package: Option<Package>,
    /// Whether the native loader allows following links.
    pub follow_links: bool,
    /// Whether links can leave the source directory. Personal sources can then share files with
    /// other folders on this computer and projects with the rest of the project. Directories that
    /// personal configuration declares never do.
    pub allow_shared: bool,
    /// Files already registered from other directories. Skips them when directories overlap to
    /// avoid duplicate registration.
    pub known: &'a [PathBuf],
}

impl<'a> TreeRules<'a> {
    /// Preserves the current traversal scope. Tools can further restrict directory and file
    /// selection independently.
    pub(crate) const fn new(patterns: &'a [&'a str]) -> Self {
        Self {
            patterns,
            ignore_case: false,
            accepts: |_, _| true,
            max_depth: None,
            hidden: true,
            skip: &["node_modules", ".git", ".ssh", "credentials"],
            probe_skipped: false,
            package: None,
            follow_links: true,
            allow_shared: true,
            known: &[],
        }
    }

    /// Checks whether traversal from `root` would find `path` so it can claim files already
    /// registered elsewhere.
    pub(crate) fn covers(&self, root: &Path, path: &Path) -> bool {
        path.strip_prefix(root).is_ok_and(|local| {
            let depth = local.components().count().saturating_sub(1);
            self.max_depth.is_none_or(|limit| depth <= limit) && self.matches(path, depth)
        })
    }

    /// Matches suffixes and exact names using the current tool's case rules. The tool supplies
    /// additional path layout checks.
    fn matches(&self, path: &Path, depth: usize) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| {
                self.patterns.iter().any(|pattern| {
                    let tail = if pattern.starts_with('.') {
                        name.get(name.len().saturating_sub(pattern.len())..)
                    } else {
                        Some(name)
                    };
                    tail.is_some_and(|part| {
                        if self.ignore_case {
                            part.eq_ignore_ascii_case(pattern)
                        } else {
                            part == *pattern
                        }
                    })
                })
            })
            && (self.accepts)(path, depth)
    }
}

impl Discovery<'_> {
    /// Recurses only into extension directories specified by the rules. Records coverage gaps
    /// caused by mounts, permissions, and redirection. Tags each file with this directory so the
    /// list can group files by source.
    pub(crate) fn tree(&mut self, directory: &str, kind: Category, rules: TreeRules<'_>) {
        let start = self.root.join(directory);
        let first = self.catalog.files.len();
        self.walk(start.clone(), directory, kind, rules);
        for index in first..self.catalog.files.len() {
            self.place(index, &start, true);
        }
    }

    /// Registers matching files depth first from `start`. The `directory` path is relative to the
    /// source root. An empty path means the root itself.
    fn walk(&mut self, start: PathBuf, directory: &str, kind: Category, rules: TreeRules<'_>) {
        if !directory.is_empty() && self.catalog.trees.len() < ENTRY_LIMIT {
            self.catalog.trees.push(start.clone());
        }
        // A declared directory is walked from its own root. Its links can't grant new access, but
        // the whole project is already open.
        let declared = directory.is_empty() && self.scope != Scope::Project;
        let shared = rules.allow_shared && !declared;
        // Check the current ancestor chain for cycles so sibling entries pointing to the same
        // object can both be registered.
        let mut todo = vec![(start, Vec::<PathBuf>::new(), false)];
        while let Some((path, mut ancestors, marker_only)) = todo.pop() {
            let depth = ancestors.len();
            if !rules.follow_links && disk::is_link(&path) {
                continue;
            }
            let dir = match paths::reference_dir(&path) {
                Ok(dir) => dir,
                Err((ReferenceProblem::Missing, _)) => continue,
                Err((problem, _)) => {
                    self.store(path, kind, None, Err(problem));
                    continue;
                }
            };
            if self.remaining == 0 {
                self.catalog.incomplete = true;
                return;
            }
            // Verify skill folders named like private directories using their `SKILL.md` files.
            // Other contents remain off limits.
            let checked = if marker_only && private_path(Path::new(name_of(&path))) {
                self.boundary(&path.join(SKILL), &dir.join(SKILL), kind, shared)
            } else {
                self.boundary(&path, &dir, kind, shared)
            };
            if let Err(problem) = checked {
                self.store(path, kind, None, Err(problem));
                continue;
            }
            if ancestors.contains(&dir) {
                self.store(path, kind, None, Err(ReferenceProblem::BrokenLink));
                continue;
            }
            if depth > rules.max_depth.unwrap_or(MAX_DEPTH) {
                self.catalog.incomplete = true;
                continue;
            }
            let Some(names) = self.observed.names(&path, &dir) else {
                self.store(path, kind, None, Err(ReferenceProblem::Unavailable));
                continue;
            };
            if path != dir && disk::is_link(&path) && self.catalog.trees.len() < ENTRY_LIMIT {
                self.catalog.trees.push(dir.clone());
                self.catalog.watched.push(path.clone());
            }
            ancestors.push(dir.clone());
            let mut children = vec![];
            let mut files = vec![];
            for name in names.iter() {
                if self.remaining == 0 {
                    self.catalog.incomplete = true;
                    break;
                }
                self.remaining -= 1;
                let Some(name) = name else {
                    self.catalog.incomplete = true;
                    continue;
                };
                let local = path.join(name);
                let hidden = !rules.hidden && name.as_encoded_bytes().starts_with(b".");
                // Skills can be named `memory` or `credentials`. Check only the `SKILL.md` directly
                // inside such a folder.
                let named = !hidden && kind == Category::Skills && private_path(Path::new(&name));
                let skip = hidden || named || rules.skip.iter().any(|n| name == *n);
                let probe = named || skip && rules.probe_skipped && rules.package.is_some();
                if skip && !probe {
                    continue;
                }
                let can_enter = !marker_only && rules.max_depth.is_none_or(|limit| depth < limit);
                let seen = disk::look(&dir.join(name));
                if matches!(seen, disk::Seen::Link(_)) && !rules.follow_links {
                    continue;
                }
                // Even at the depth limit, a matching suffix can't turn a link to a directory into
                // a file.
                let directory = matches!(seen, disk::Seen::Dir)
                    || (matches!(seen, disk::Seen::Link(_)) && paths::real_dir(&local).is_some());
                if directory {
                    if can_enter {
                        children.push((local, probe));
                    }
                    continue;
                }
                match seen {
                    disk::Seen::Unavailable => self.catalog.incomplete = true,
                    disk::Seen::Link(_) | disk::Seen::File
                        if !skip && rules.matches(&local, depth) =>
                    {
                        files.push(local)
                    }
                    disk::Seen::Link(_) if paths::real_file(&local).is_none() => {
                        if let Err((problem, _)) = paths::reference_dir(&local) {
                            self.store(local, kind, None, Err(problem));
                        }
                    }
                    _ => {}
                }
            }
            // Process package entries before flat files. Change the usual traversal order only when
            // the tool specifies a stopping rule.
            if let Some(package) = &rules.package {
                if let Some(n) = files.iter().position(|file| file.ends_with(package.marker)) {
                    let index = self.catalog.files.len();
                    let marker = files.swap_remove(n);
                    if !rules.known.contains(&marker) {
                        self.entry(marker, kind, None, shared);
                    }
                    if marker_only
                        || self.catalog.files.len() == index
                        || !(package.descend)(self, index)
                    {
                        continue;
                    }
                } else if marker_only {
                    continue;
                }
            }
            files.retain(|file| !rules.known.contains(file));
            files.sort();
            for name in files {
                self.entry(name, kind, None, shared);
            }
            children.sort_unstable_by(|a, b| b.cmp(a));
            todo.extend(
                children
                    .into_iter()
                    .map(|(child, probe)| (child, ancestors.clone(), probe)),
            );
        }
    }
}

/// The name of the last path component.
fn name_of(path: &Path) -> &std::ffi::OsStr {
    path.file_name().unwrap_or_default()
}

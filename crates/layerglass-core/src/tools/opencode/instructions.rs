//! Registers OpenCode's default instructions and expands files and patterns from the `instructions`
//! setting. The `rules` module orders the results for the project and personal pages. See
//! <https://opencode.ai/docs/instructions/> for instructions and
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/instruction.ts>
//! for search rules.
use super::skill_folders::HIDDEN;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, Scope},
};
use crate::sources::{
    Discovery, Fact,
    declarations::State::*,
    json::Document,
    references::{MAX_INCLUDES, Watch, permitted},
    tree::{MissingDirectory, Pattern},
};
use crate::{fs::disk, fs::paths, sources::private_path};
use globset::GlobBuilder;
use std::path::{Path, PathBuf};

/// OpenCode skips instruction files larger than this limit. For default instructions, it tries the
/// next file in the group.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/session/instructions.ts>
const MAX_BYTES: u64 = 512 * 1024;

/// Checks whether a registered instruction file exceeds OpenCode's size limit.
pub(super) fn too_large(scan: &Discovery<'_>, file: usize) -> bool {
    scan.catalog.registry[file]
        .as_ref()
        .is_some_and(|reg| reg.stamp.size > MAX_BYTES)
}

/// A group of default instruction files tried in order. Only the first readable file takes effect.
/// Later files are marked as overridden by it.
#[derive(Default)]
pub(super) struct Fallback {
    adopted: Option<(usize, String)>,
    /// An earlier file that exists but Layerglass can't read. OpenCode may use it.
    blocked: Option<usize>,
}

impl Fallback {
    /// Registers the next candidate file in the current directory.
    pub(super) fn file(&mut self, scan: &mut Discovery<'_>, name: &str) {
        let index = scan.catalog.files.len();
        let shadowed = self.adopted.as_ref().map(|(_, path)| path.clone());
        let path = scan.fixed(scan.root.join(name), Category::Instructions, shadowed);
        if self.adopted.is_some() || scan.catalog.files.len() == index {
            return;
        }
        match path {
            Some(path) if super::legacy(scan.version) || !too_large(scan, index) => {
                self.adopted = Some((index, path));
            }
            Some(_) => {}
            None if scan.catalog.files[index].problem == Some(ReferenceProblem::BrokenLink) => {}
            None => self.blocked = Some(index),
        }
    }

    /// Returns both file IDs if the choice depends on an unreadable file.
    pub(super) fn doubtful(self) -> Option<(usize, usize)> {
        Some((self.adopted?.0, self.blocked?))
    }
}

/// Expands files only in directories the user granted access to. Hidden directories can supply
/// instructions, as in the official `.cursor/rules/*.md` example. Skips dependencies, repository
/// data, credentials, and session directories.
fn allowed(base: &Path, path: &Path) -> bool {
    !private_path(path)
        && path.strip_prefix(base).is_ok_and(|local| {
            local.components().all(|part| {
                let name = part.as_os_str().to_string_lossy();
                !matches!(name.as_ref(), "node_modules" | ".git" | ".ssh")
            })
        })
}

/// Accepts only common text file extensions for instruction files.
fn is_text(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["md", "mdc", "markdown", "txt"]
            .iter()
            .any(|text| ext == *text)
    })
}

/// Checks whether the text is a wildcard pattern.
fn is_pattern(text: &str) -> bool {
    text.contains(['*', '?', '[', '{'])
}

/// Checks whether the path is independent of the startup directory.
fn is_full(name: &str) -> bool {
    name.starts_with("~/") || Path::new(name).is_absolute()
}

/// The directory before the first wildcard, or the file's parent directory if there are no
/// wildcards.
fn fixed_folder(path: &Path) -> PathBuf {
    let mut folder: PathBuf = path
        .components()
        .take_while(|part| !is_pattern(&part.as_os_str().to_string_lossy()))
        .collect();
    if folder == path {
        folder.pop();
    }
    folder
}

/// Where a settings file can point for instructions.
struct Area {
    config: PathBuf,
    scope: Scope,
}

impl Area {
    /// Resolves a declaration to a permitted directory and a path within it, or returns the reason
    /// it can't be read. Parent configurations can name files in the selected directory but can't
    /// use relative paths to reach neighboring projects. Other locations in the home folder require
    /// full paths in settings that don't ship with the project.
    fn locate(&self, scan: &Discovery<'_>, name: &str) -> Result<(PathBuf, PathBuf), Reason> {
        if name.starts_with("http://") || name.starts_with("https://") {
            return Err(Reason::RuntimeRequired);
        }
        if name.contains(['$', ':']) {
            return Err(Reason::OutsideScope);
        }
        let base = scan.project.unwrap_or(&self.config).to_owned();
        // Inherited instructions can explicitly include the working directory in the path.
        let direct = scan.roots.resolve(name, &self.config);
        let path = if self.scope == Scope::Parent && direct.starts_with(&base) {
            direct
        } else {
            scan.roots.resolve(name, &base)
        };
        if !is_text(&path) {
            return Err(Reason::UnsupportedFormat);
        }
        if allowed(&base, &path) {
            return Ok((base, path));
        }
        // Settings distributed with a project can't make Layerglass read files outside it.
        let shared = matches!(self.scope, Scope::Project | Scope::Parent);
        if shared {
            return Err(Reason::OutsideScope);
        }
        if allowed(&self.config, &path) {
            return Ok((self.config.clone(), path));
        }
        let home = &scan.roots.home;
        let folder = fixed_folder(&path);
        // A wildcard pattern must specify at least one directory below the home folder to avoid
        // walking the entire home folder.
        let bounded = permitted(&folder, home, HIDDEN) || folder == *home && !is_pattern(name);
        if is_full(name) && bounded && allowed(&folder, &path) {
            Ok((folder, path))
        } else {
            Err(Reason::OutsideScope)
        }
    }
}

/// Expands `instructions` from one settings file.
pub(super) fn declared(
    scan: &mut Discovery<'_>,
    file: usize,
    doc: &Document,
    explicit: &mut Vec<usize>,
) {
    let Some(value) = doc.data.get("instructions") else {
        return;
    };
    let location = doc.at(&["instructions"]);
    let Some(entries) = value.as_array() else {
        scan.record(
            file,
            Fact::new(
                Category::Instructions,
                "instructions",
                Invalid,
                Reason::InvalidDeclaration,
                location,
            ),
        );
        return;
    };
    let Some(reg) = scan.catalog.registry[file].as_ref() else {
        return;
    };
    let area = Area {
        config: reg.root.clone(),
        scope: scan.catalog.files[file].scope,
    };
    if entries.len() > MAX_INCLUDES {
        scan.catalog.incomplete = true;
    }
    for (n, entry) in entries.iter().take(MAX_INCLUDES).enumerate() {
        let location = doc.at(&["instructions", &n.to_string()]);
        let Some(name) = entry.as_str() else {
            scan.record(
                file,
                Fact::new(
                    Category::Instructions,
                    "instructions",
                    Invalid,
                    Reason::InvalidDeclaration,
                    location,
                ),
            );
            continue;
        };
        let reason = match area.locate(scan, name) {
            Err(reason) => Some(reason),
            Ok((base, path)) => {
                let own = scan
                    .project
                    .is_some_and(|project| base.starts_with(project));
                scan.layer(
                    if own {
                        Scope::Project
                    } else {
                        Scope::Configured
                    },
                    base.clone(),
                );
                let matches = if is_pattern(name) {
                    instruction_glob(scan, &base, &path)
                } else {
                    scan.watch_dynamic(&path, &base, Watch::File);
                    vec![path]
                };
                let mut found = false;
                for candidate in matches {
                    // OpenCode follows symbolic links. Register the file as usual if the target
                    // stays in the authorized directory. Otherwise, record only a gap.
                    if paths::real_file(&candidate).is_none_or(|real| !allowed(&base, &real)) {
                        scan.catalog.incomplete = true;
                        continue;
                    }
                    let registered = scan
                        .catalog
                        .registry
                        .iter()
                        .position(|reg| reg.as_ref().is_some_and(|r| r.path == candidate));
                    let index = match registered {
                        Some(i) if scan.catalog.files[i].kind == Category::Instructions => i,
                        Some(_) => continue,
                        None => {
                            let index = scan.catalog.files.len();
                            if scan
                                .register(candidate, Category::Instructions, None)
                                .is_none()
                            {
                                continue;
                            }
                            index
                        }
                    };
                    if !explicit.contains(&index) {
                        scan.catalog.files[index].declared_by =
                            Some(scan.catalog.files[file].path.clone());
                        explicit.push(index);
                    }
                    found = true;
                }
                // OpenCode searches upward for relative paths from its startup directory. The
                // Personal page has no such directory.
                let missing = if scan.project.is_none() && !is_full(name) {
                    Reason::EntryPointRequired
                } else {
                    Reason::IncompleteSource
                };
                (!found).then_some(missing)
            }
        };
        if let Some(reason) = reason {
            scan.catalog.incomplete = true;
            scan.record(
                file,
                Fact::new(Category::Instructions, name, Unconfirmed, reason, location),
            );
        }
    }
}

/// Lists matching files. Narrows the search to the pattern's fixed prefix and shares the current
/// file scan's traversal budget. Never runs a shell.
fn instruction_glob(scan: &mut Discovery<'_>, base: &Path, pattern: &Path) -> Vec<PathBuf> {
    const PATTERN_LIMIT: usize = 512;
    let Some(relative) = pattern
        .strip_prefix(base)
        .ok()
        .and_then(Path::to_str)
        .filter(|s| s.len() <= PATTERN_LIMIT)
    else {
        return vec![];
    };
    let normalized = relative.replace(std::path::MAIN_SEPARATOR, "/");
    let relative = normalized.as_str();
    let Ok(glob) = GlobBuilder::new(relative).literal_separator(true).build() else {
        return vec![];
    };
    let matcher = glob.compile_matcher();
    let mut start = base.to_path_buf();
    for part in relative.split('/') {
        if is_pattern(part) {
            break;
        }
        start.push(part);
    }
    let tree = Pattern::new(start, pattern);
    scan.watch_dynamic(
        &tree.start,
        base,
        if tree.depth == 0 && relative.ends_with(".md") {
            Watch::Markdown
        } else {
            Watch::Tree
        },
    );
    let mut found = tree.files(
        scan,
        MissingDirectory::Incomplete,
        |path| allowed(base, path),
        |scan, path, seen| {
            // Match file links by the link name. Skip directory links and mark the scan incomplete.
            match seen {
                disk::Seen::File => {}
                disk::Seen::Link(_) if paths::real_file(path).is_some() => {}
                disk::Seen::Link(_) => {
                    scan.catalog.incomplete |= paths::real_dir(path).is_some();
                    return false;
                }
                _ => return false,
            }
            path.strip_prefix(base).is_ok_and(|p| matcher.is_match(p))
        },
    );
    found.sort();
    found
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/opencode/instruction_patterns.rs"]
mod tests;

//! Determines where to read (`Roots`), how to display paths, and where paths in files point.
//! Follows symbolic links one step at a time without accessing network locations (`follow`). File
//! reads and directory listings use `follow_existing` to verify the destination. As required by
//! docs/security-model.md, each step is checked before lookup so paths under `/net` and `/Network`
//! are never queried. Traversal follows at most 40 symbolic links.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::fs::disk::{self, Seen};
use crate::model::ReferenceProblem;

/// The user's home folder and the system root (`/` on Unix or `C:\` on Windows). Tests point both
/// at temporary directories to avoid reading the host's files.
#[derive(Debug, Clone)]
pub struct Roots {
    pub home: PathBuf,
    /// The system account's short username for per-user managed preference paths. Tests set it
    /// explicitly in temporary environments.
    pub user_name: Option<String>,
    /// The file system root for system paths such as `/Library/Application Support`.
    pub system: PathBuf,
    /// Folders the user added manually in Layerglass settings. Each is a setup for the tool whose
    /// files it contains.
    pub added: Vec<PathBuf>,
}

impl Roots {
    /// Returns the current user's home folder and the actual file system root, or `None` if the
    /// home folder can't be found. The app interface supplies manually added folders separately.
    pub fn current() -> Option<Self> {
        std::env::home_dir().map(|home| Self {
            home,
            user_name: current_user_name(),
            #[cfg(unix)]
            system: PathBuf::from("/"),
            #[cfg(windows)]
            system: PathBuf::from("C:\\"),
            added: Vec::new(),
        })
    }

    /// Resolves a system location. `rel` is relative to the file system root, as in
    /// `Library/Application Support/ClaudeCode/CLAUDE.md`, so the path still works when tests
    /// substitute a different root.
    pub(crate) fn system_path(&self, rel: &str) -> PathBuf {
        self.system.join(rel)
    }

    /// Lists eligible directories from `dir` up to and including the boundary. On Unix, the default
    /// system root `/` allows discovery of instructions above the project. Searches for `.git` and
    /// inherited configuration stay within the home, system, and explicitly added directories.
    pub(crate) fn ancestors(&self, dir: &Path) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::successors(Some(normalize(dir)), |folder| {
            folder.parent().map(Path::to_path_buf)
        })
        .take_while(|folder| {
            folder.starts_with(&self.system)
                || folder.starts_with(&self.home)
                || self.added.iter().any(|root| folder.starts_with(root))
        })
    }

    /// Uses the interface's abbreviations for the home folder and system root. Keeps the original
    /// path for file identity and masks credential-like segments whenever the path is displayed.
    pub fn display(&self, path: &Path) -> String {
        let shown = if let Ok(rest) = path.strip_prefix(&self.home) {
            if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            }
        } else if cfg!(unix)
            && self.system != Path::new("/")
            && let Ok(rest) = path.strip_prefix(&self.system)
        {
            format!("/{}", rest.display())
        } else {
            path.display().to_string()
        };
        crate::redact::mask(&shown)
    }

    /// Resolves a path written in a file. `~` denotes the home folder and `~/…` a path under it.
    /// Absolute paths need no base. Other paths are relative to `base`, the directory containing
    /// the file. Removes `.` and `..` without accessing the disk.
    pub(crate) fn resolve(&self, written: &str, base: &Path) -> PathBuf {
        normalize(&self.written_path(written, base))
    }

    /// Expands home folder and relative paths, leaving parent directory components in place for
    /// now.
    pub(crate) fn written_path(&self, written: &str, base: &Path) -> PathBuf {
        if written == "~" {
            self.home.clone()
        } else if let Some(rest) = written.strip_prefix("~/") {
            self.home.join(rest)
        } else if Path::new(written).is_absolute() {
            PathBuf::from(written)
        } else {
            base.join(written)
        }
    }
}

/// Gets the current account's short username from macOS. The app calls this at its production entry
/// point. See <https://developer.apple.com/documentation/foundation/nsusername()>.
#[cfg(target_os = "macos")]
fn current_user_name() -> Option<String> {
    let name = objc2_foundation::NSUserName().to_string();
    (!name.is_empty()).then_some(name)
}

/// Other platforms don't have the macOS directory for per-user managed preferences.
#[cfg(not(target_os = "macos"))]
fn current_user_name() -> Option<String> {
    None
}

/// Removes `.` and `..` without accessing the disk, keeping the path close to how it was written.
/// Each `..` removes the preceding component even if it's a symbolic link. [`follow`] handles
/// symbolic links.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            // Ignore `.`.
            Component::CurDir => {}
            // Remove the preceding component for `..` unless we're already at the root.
            Component::ParentDir => {
                out.pop();
            }
            // Copy the root and ordinary names as written.
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Checks whether the path requires walking up actual directories. If a symbolic link is involved,
/// removing parent directory components before resolution can't establish that the target is
/// missing.
pub(crate) fn has_parent_component(path: &Path) -> bool {
    path.components().any(|part| part == Component::ParentDir)
}

/// Identifies network locations, which we never follow because even a lookup could contact the
/// named host. Claude Code also skips them (see "Share rules across projects with symlinks" at
/// <https://code.claude.com/docs/en/memory>). Paths under `/net` or `/Network` count regardless of
/// case. The default macOS file system is case-insensitive, so `/NET/host` also goes through
/// `/net`.
pub(crate) fn is_network(path: &Path) -> bool {
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = path.components().next()
        && !matches!(prefix.kind(), std::path::Prefix::Disk(_))
    {
        return true;
    }
    let mut parts = path.components();
    // The entire first component under the root must be `net` or `network`. A path like `/netdata`
    // doesn't count.
    matches!(parts.next(), Some(Component::RootDir))
        && parts
            .next()
            .and_then(|first| first.as_os_str().to_str())
            .is_some_and(|first| {
                first.eq_ignore_ascii_case("net") || first.eq_ignore_ascii_case("network")
            })
}

/// The maximum number of symbolic links to follow. Beyond this limit, traversal stops on the
/// assumption that the links form a loop. Operating systems impose similar limits.
const MAX_HOPS: usize = 40;

/// Why path resolution stopped. The interface reports network locations, broken links, and missing
/// files separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unreachable {
    /// The path enters a network location (`/net` or `/Network`). Lookups stop here to avoid
    /// contacting another host.
    Network,
    /// A broken symbolic link. Traversal exceeded `MAX_HOPS`, usually because of a loop, or the
    /// link itself couldn't be read.
    BadLink,
    /// The same link and remaining path occurred again, confirming a loop.
    LinkLoop,
    /// The current read environment can't establish that the path is readable locally, or the path
    /// passes through a cloud placeholder that hasn't been downloaded.
    Unavailable,
}

/// Follows symbolic links in an absolute path, checking for network locations before each lookup.
/// Rejects relative paths because their starting location can't be verified. Returns `None` on
/// failure. Use [`try_follow`] for the reason. If a component is missing, even in a link target,
/// resolves the remaining path without further disk access.
pub(crate) fn follow(path: &Path) -> Option<PathBuf> {
    try_follow(path).ok()
}

/// Follows symbolic links like [`follow`] and returns the reason ([`Unreachable`]) if the
/// destination can't be reached.
pub(crate) fn try_follow(path: &Path) -> Result<PathBuf, Unreachable> {
    follow_with(
        &normalize(path),
        &mut crate::fs::read_scope::Entries::default(),
    )
    .map(|(path, _, _)| path)
}

/// For imports with parent directory components, compares resolution in the original order with
/// resolution after removing those components. If the results differ, there's no reliable evidence
/// that the import loads.
pub(crate) fn same_parent_resolution(original: &Path, normalized: &Path) -> bool {
    if !has_parent_component(original) {
        return true;
    }
    let original = follow_with(original, &mut crate::fs::read_scope::Entries::default());
    let normalized = follow_with(normalized, &mut crate::fs::read_scope::Entries::default());
    matches!((original, normalized), (Ok(a), Ok(b)) if a == b)
}

/// Requires the destination to exist when the caller will immediately read contents, metadata, or
/// directory entries. Reuses the descriptors from the same traversal.
pub(crate) fn follow_existing(
    path: &Path,
    entries: &mut crate::fs::read_scope::Entries,
) -> std::io::Result<(PathBuf, crate::fs::read_scope::Stat)> {
    let (path, exists, _) =
        follow_with(&normalize(path), entries).map_err(|_| crate::fs::read_scope::denied())?;
    if !exists {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let stat = entries.endpoint(&path)?;
    Ok((path, stat))
}

/// Resolves the entry again before previewing a resource member. Types and links cached during
/// discovery serve only as filters and grant no read access. The caller opens the target with the
/// same descriptors so a fresh path lookup can't lead outside the directory.
pub(crate) fn resource_member(
    path: &Path,
    root: &Path,
    want: crate::fs::read_scope::FileType,
) -> Option<(PathBuf, crate::fs::read_scope::Entries)> {
    let _fresh = disk::Remembering::pause();
    let mut entries = crate::fs::read_scope::Entries::default();
    let (real, stat) = follow_existing(path, &mut entries).ok()?;
    (real.starts_with(root) && crate::fs::read_scope::kind(&stat) == want)
        .then_some((real, entries))
}

/// Uses one set of directory descriptors per traversal. Returns the resolved path, whether the
/// destination exists, and whether a link target is missing.
pub(crate) fn follow_with(
    path: &Path,
    entries: &mut crate::fs::read_scope::Entries,
) -> Result<(PathBuf, bool, bool), Unreachable> {
    disk::followed(path, || follow_recording_links(path, entries, |_| {}))
}

/// Registers watches for retargeting of each link along the actual path, including links
/// encountered while resolving other link targets. The no-op callback used for ordinary resolution
/// allocates no path table.
pub(crate) fn follow_recording_links(
    path: &Path,
    entries: &mut crate::fs::read_scope::Entries,
    mut link: impl FnMut(&Path),
) -> Result<(PathBuf, bool, bool), Unreachable> {
    // Stop at network locations. Relative paths have no verifiable root.
    if is_network(path) {
        return Err(Unreachable::Network);
    }
    if !path.is_absolute() {
        return Err(Unreachable::Unavailable);
    }
    // Store the remaining components in reverse order so `pop` takes the next one from the end.
    let mut pending: Vec<(OsString, bool)> = parts(path)
        .into_iter()
        .rev()
        .map(|part| (part, false))
        .collect();
    // Start at the root and track how far we've come.
    let mut current = path
        .ancestors()
        .last()
        .ok_or(Unreachable::Unavailable)?
        .to_owned();
    let mut hops = 0;
    let mut visited = HashSet::new();
    let mut exists = true;
    let mut dangling = false;
    while let Some((part, link_target)) = pending.pop() {
        // A link target can contain `..`. Move up one level.
        if part == ".." {
            current.pop();
            continue;
        }
        let next = current.join(&part);
        // Check first so we never query a network location.
        if is_network(&next) {
            return Err(Unreachable::Network);
        }
        // Inspect only this component, without following links.
        match disk::look_along(&next, entries) {
            Seen::Unavailable => return Err(Unreachable::Unavailable),
            Seen::Link(target) => {
                link(&next);
                if !visited.insert((next, pending.clone())) {
                    return Err(Unreachable::LinkLoop);
                }
                hops += 1;
                // Treat the link as broken if its target can't be read or traversal exceeds the
                // limit.
                let target = target
                    .filter(|_| hops <= MAX_HOPS)
                    .ok_or(Unreachable::BadLink)?;
                // Restart at the root for an absolute target. For a relative target, continue from
                // the link's directory (`current`).
                if target.is_absolute() {
                    current = target
                        .ancestors()
                        .last()
                        .ok_or(Unreachable::Unavailable)?
                        .to_owned();
                }
                // Process the target's components before the rest of the path.
                pending.extend(parts(&target).into_iter().rev().map(|part| (part, true)));
            }
            // This component is missing. Append the rest of the path without querying the disk
            // again.
            Seen::Missing => {
                exists = false;
                dangling = link_target;
                current = next;
                while let Some((rest, _)) = pending.pop() {
                    if rest == ".." {
                        current.pop();
                    } else {
                        current.push(rest);
                    }
                }
                break;
            }
            // Advance to the regular file, directory, or other entry.
            Seen::File | Seen::Dir | Seen::Other => current = next,
        }
    }
    // Following the links can still leave us at a network location.
    if is_network(&current) {
        return Err(Unreachable::Network);
    }
    if !crate::fs::read_scope::allows(&current) {
        return Err(Unreachable::Unavailable);
    }
    Ok((current, exists, dangling))
}

/// Verifies a reference target in a single local path traversal. If it's missing, returns a
/// location to watch for creation. If access is restricted, returns no target location.
pub(crate) fn reference_file(path: &Path) -> Result<PathBuf, (ReferenceProblem, Option<PathBuf>)> {
    reference(
        path,
        Seen::File,
        &mut crate::fs::read_scope::Entries::default(),
    )
}

/// Checks a local directory required by the configuration and distinguishes a missing directory
/// from an unreadable one.
pub(crate) fn reference_dir(path: &Path) -> Result<PathBuf, (ReferenceProblem, Option<PathBuf>)> {
    reference(
        path,
        Seen::Dir,
        &mut crate::fs::read_scope::Entries::default(),
    )
}

/// Reuses a verified parent directory for discovery at the same level. Still checks each child's
/// mount, links, and type and locates the parent again when changing levels. Returns only a path.
/// Registering file contents or a directory requires reopening from the root because discovery
/// grants no subsequent access.
pub(crate) fn reference(
    path: &Path,
    expected: Seen,
    entries: &mut crate::fs::read_scope::Entries,
) -> Result<PathBuf, (ReferenceProblem, Option<PathBuf>)> {
    let (real, exists, linked) = follow_with(&normalize(path), entries).map_err(|failure| {
        let problem = match failure {
            Unreachable::Network => ReferenceProblem::Network,
            Unreachable::LinkLoop => ReferenceProblem::BrokenLink,
            Unreachable::BadLink | Unreachable::Unavailable => ReferenceProblem::Unavailable,
        };
        (problem, None)
    })?;
    if !exists {
        let problem = if linked {
            ReferenceProblem::BrokenLink
        } else {
            ReferenceProblem::Missing
        };
        return Err((problem, Some(real)));
    }
    match disk::look(&real) {
        seen if seen == expected => Ok(real),
        Seen::File | Seen::Dir | Seen::Other => Err((ReferenceProblem::WrongType, None)),
        // The target may have been replaced between the two restricted metadata checks. Treat that
        // as unconfirmed too.
        Seen::Missing | Seen::Link(_) | Seen::Unavailable => {
            Err((ReferenceProblem::Unavailable, None))
        }
    }
}

/// Returns the named components of a path, keeping `..` and removing `.` and the root.
fn parts(path: &Path) -> Vec<OsString> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_os_string()),
            Component::ParentDir => Some(OsString::from("..")),
            _ => None,
        })
        .collect()
}

/// Returns the resolved path of a regular file, or `None` for a missing file, directory, device,
/// pipe, or network location.
pub fn real_file(path: &Path) -> Option<PathBuf> {
    let real = follow(path)?;
    // `real` contains no symbolic links, so inspect the entry itself.
    (disk::look(&real) == Seen::File).then_some(real)
}

/// Returns the file's last modification time as a Unix timestamp in seconds. Checks metadata
/// without opening the file and uses the target for symbolic links. Returns `None` if the file is
/// missing or the system can't supply a time.
pub(crate) fn modified(path: &Path) -> Option<u64> {
    let real = real_file(path)?;
    u64::try_from(crate::fs::read_scope::metadata(&real).ok()?.st_mtime).ok()
}

/// Confirms that a path is missing. Follows links at every level first, covering both paths through
/// links and dangling links. An unreadable path doesn't count as missing.
pub(crate) fn missing(path: &Path) -> bool {
    let mut entries = crate::fs::read_scope::Entries::default();
    follow_with(&normalize(path), &mut entries).is_ok_and(|(_, exists, _)| !exists)
}

/// Returns the resolved path of a directory, or `None` if the path is missing, isn't a directory,
/// or points to a network location.
pub(crate) fn real_dir(path: &Path) -> Option<PathBuf> {
    let real = follow(path)?;
    (disk::look(&real) == Seen::Dir).then_some(real)
}

#[cfg(test)]
#[path = "../../tests/unit/fs/paths.rs"]
mod tests;

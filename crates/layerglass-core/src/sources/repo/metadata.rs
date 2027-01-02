//! Reads Git metadata. Checks every file against local path restrictions and temporary root
//! boundaries before reading a limited number of bytes into memory. See
//! <https://git-scm.com/docs/gitformat-index> for the index format and gitrepository-layout for the
//! repository layout.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::model::LocalTrustIssue;
use crate::{fs::disk, fs::read_scope};

/// Caps the size of one index and the memory allocated to parse it so large or damaged indexes
/// can't consume unbounded memory.
pub(super) const INDEX_BYTES: usize = 64 * 1024 * 1024;
/// Read limit for Git pointer files and repository configuration.
const METADATA_BYTES: usize = 1024 * 1024;

/// Reads a file within the declared roots and local path restrictions. Returns `None` for a missing
/// file and preserves distinct reasons for access denial and format errors.
pub(super) fn read(
    roots: &Roots,
    path: &Path,
    limit: usize,
) -> Result<Option<Vec<u8>>, LocalTrustIssue> {
    if roots.ancestors(&paths::normalize(path)).next().is_none() {
        return Err(LocalTrustIssue::Unreadable);
    }
    let parent = path
        .parent()
        .and_then(paths::real_dir)
        .ok_or(LocalTrustIssue::Unreadable)?;
    let checked = parent.join(path.file_name().ok_or(LocalTrustIssue::Invalid)?);
    if matches!(disk::look(&checked), disk::Seen::Missing) {
        return match read_scope::metadata(&checked) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            _ => Err(LocalTrustIssue::Unreadable),
        };
    }
    let real = paths::real_file(&checked).ok_or(LocalTrustIssue::Unreadable)?;
    if roots.ancestors(&real).next().is_none() {
        return Err(LocalTrustIssue::Unreadable);
    }
    let file = read_scope::open_regular(&real).map_err(|_| LocalTrustIssue::Unreadable)?;
    read_scope::read_limited(file, limit as u64)
        .map(Some)
        .map_err(|error| {
            if error.kind() == ErrorKind::InvalidData {
                LocalTrustIssue::TooLarge
            } else {
                LocalTrustIssue::Unreadable
            }
        })
}

/// Reads a UTF-8 Git metadata file. Distinguishes missing files from unreadable content and keeps
/// the text out of reports and search.
pub(super) fn text(roots: &Roots, path: &Path) -> Result<Option<String>, LocalTrustIssue> {
    read(roots, path, METADATA_BYTES)?
        .map(|bytes| String::from_utf8(bytes).map_err(|_| LocalTrustIssue::Invalid))
        .transpose()
}

/// Finds the nearest .git by searching upward from the project and returns the working directory
/// root and actual Git directory without running Git.
pub(super) fn repository(
    roots: &Roots,
    file: &Path,
    watched: &mut Vec<PathBuf>,
) -> Result<Option<(PathBuf, PathBuf)>, LocalTrustIssue> {
    let Some(parent) = file.parent() else {
        return Err(LocalTrustIssue::Invalid);
    };
    for root in roots.ancestors(parent) {
        let marker = root.join(".git");
        // Watch for creation of a missing .git too. Keep ancestors above the home folder outside
        // the watch scope.
        if root == roots.home || !roots.home.starts_with(&root) {
            watched.push(marker.clone());
        }
        let parent = paths::real_dir(&root).ok_or(LocalTrustIssue::Unreadable)?;
        let marker_at = parent.join(".git");
        match disk::look(&marker_at) {
            disk::Seen::Missing => {
                if !matches!(read_scope::metadata(&marker_at), Err(error) if error.kind() == ErrorKind::NotFound)
                {
                    return Err(LocalTrustIssue::Unreadable);
                }
            }
            disk::Seen::Unavailable => return Err(LocalTrustIssue::Unreadable),
            _ => {
                if let Some(directory) = paths::real_dir(&marker) {
                    return Ok(Some((root, directory)));
                }
                let content = text(roots, &marker)?.ok_or(LocalTrustIssue::Unreadable)?;
                let target = content
                    .trim()
                    .strip_prefix("gitdir:")
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(LocalTrustIssue::Invalid)?;
                let target = paths::normalize(&root.join(target.trim()));
                if roots.ancestors(&target).next().is_none() {
                    return Err(LocalTrustIssue::Unreadable);
                }
                let directory = paths::real_dir(&target).ok_or(LocalTrustIssue::Unreadable)?;
                if roots.ancestors(&directory).next().is_none() {
                    return Err(LocalTrustIssue::Unreadable);
                }
                return Ok(Some((root, directory)));
            }
        }
    }
    Ok(None)
}

/// The shared configuration directory for Git worktrees. If commondir is missing, configuration
/// lives in the current Git directory.
pub(super) fn common(
    roots: &Roots,
    git: &Path,
    watched: &mut Vec<PathBuf>,
) -> Result<PathBuf, LocalTrustIssue> {
    let path = git.join("commondir");
    watched.push(path.clone());
    let Some(target) = text(roots, &path)? else {
        return Ok(git.to_path_buf());
    };
    if target.trim().is_empty() {
        return Err(LocalTrustIssue::Invalid);
    }
    let target = paths::normalize(&git.join(target.trim()));
    if roots.ancestors(&target).next().is_none() {
        return Err(LocalTrustIssue::Unreadable);
    }
    let common = paths::real_dir(&target).ok_or(LocalTrustIssue::Unreadable)?;
    if roots.ancestors(&common).next().is_none() {
        return Err(LocalTrustIssue::Unreadable);
    }
    Ok(common)
}

/// Reads the two repository settings that affect index decoding and path comparison. Skips user
/// configuration and files referenced by include directives.
pub(super) fn configuration(text: &str) -> Result<(gix_index::hash::Kind, bool), LocalTrustIssue> {
    let mut section = String::new();
    let mut hash = gix_index::hash::Kind::Sha1;
    let mut ignore_case = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if line.starts_with('[') {
            let end = line.find(']').ok_or(LocalTrustIssue::Invalid)?;
            section = line[1..end].trim().to_ascii_lowercase();
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or((line, "true"));
        let value = value
            .split(['#', ';'])
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .to_ascii_lowercase();
        if section == "extensions" && key.trim().eq_ignore_ascii_case("objectformat") {
            hash = match value.as_str() {
                "sha1" => gix_index::hash::Kind::Sha1,
                "sha256" => gix_index::hash::Kind::Sha256,
                _ => return Err(LocalTrustIssue::Invalid),
            };
        }
        if section == "core" && key.trim().eq_ignore_ascii_case("ignorecase") {
            ignore_case = match value.as_str() {
                "true" | "yes" | "on" | "1" => true,
                "false" | "no" | "off" | "0" => false,
                _ => return Err(LocalTrustIssue::Invalid),
            };
        }
    }
    Ok((hash, ignore_case))
}

//! An in-memory set of files tracked in the Git index. gix-index parses v2, v3, v4, and extensions.
//! The metadata module handles all file reads. For split indexes, reconstructs only the paths
//! needed to check tracking. See <https://git-scm.com/docs/gitformat-index#_split_index>.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gix_index::{State, entry::Mode, hash::Kind};

use super::metadata;
use crate::fs::paths::Roots;
use crate::model::LocalTrustIssue;

/// Decoded tracked files and unexpanded sparse directories.
#[derive(Default)]
pub(super) struct Index {
    /// Regular entry paths. All conflict stages indicate that the file is tracked.
    names: HashSet<Vec<u8>>,
    /// Sparse directory entries omit their files, so matches leave tracking status unknown.
    sparse: Vec<Vec<u8>>,
}

impl Index {
    /// Looks up a repository-relative path using the repository's core.ignoreCase setting for case
    /// sensitivity.
    pub(super) fn contains(&self, path: &[u8], ignore_case: bool) -> Result<bool, LocalTrustIssue> {
        let equal = |a: &[u8], b: &[u8]| {
            if ignore_case {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        if self.names.contains(path)
            || (ignore_case && self.names.iter().any(|name| equal(name, path)))
        {
            return Ok(true);
        }
        if self.sparse.iter().any(|directory| {
            path.get(..directory.len())
                .is_some_and(|prefix| equal(prefix, directory))
        }) {
            return Err(LocalTrustIssue::SparseIndex);
        }
        Ok(false)
    }

    /// Collects one entry's path. Index paths are used only for comparison and never to open files
    /// on disk.
    fn add(&mut self, state: &State, position: usize) -> Result<(), LocalTrustIssue> {
        let entry = state
            .entries()
            .get(position)
            .ok_or(LocalTrustIssue::Invalid)?;
        let path: &[u8] = entry.path(state).as_ref();
        if path.is_empty()
            || path.starts_with(b"/")
            || path
                .split(|b| *b == b'/')
                .any(|part| part == b".." || part == b".")
        {
            return Err(LocalTrustIssue::Invalid);
        }
        if entry.mode == Mode::DIR {
            let mut directory = path.to_vec();
            if !directory.ends_with(b"/") {
                directory.push(b'/');
            }
            self.sparse.push(directory);
        } else {
            self.names.insert(path.to_vec());
        }
        Ok(())
    }
}

/// Reads a regular or split index. A missing main index counts as empty. A missing referenced index
/// leaves tracking status unknown.
pub(super) fn read(
    roots: &Roots,
    path: &Path,
    hash: Kind,
    watched: &mut Vec<PathBuf>,
) -> Result<Index, LocalTrustIssue> {
    watched.push(path.to_path_buf());
    let Some(data) = metadata::read(roots, path, metadata::INDEX_BYTES)? else {
        return Ok(Index::default());
    };
    let state = decode(&data, hash, None)?;
    let mut out = Index::default();
    let Some(link) = state
        .link()
        .filter(|link| !link.shared_index_checksum.is_null())
    else {
        state
            .verify_entries()
            .map_err(|_| LocalTrustIssue::Invalid)?;
        for position in 0..state.entries().len() {
            out.add(&state, position)?;
        }
        return Ok(out);
    };
    let shared_path = path
        .parent()
        .ok_or(LocalTrustIssue::Invalid)?
        .join(format!("sharedindex.{}", link.shared_index_checksum));
    watched.push(shared_path.clone());
    let bytes = metadata::read(roots, &shared_path, metadata::INDEX_BYTES)?
        .ok_or(LocalTrustIssue::Unreadable)?;
    let shared = decode(&bytes, hash, Some(link.shared_index_checksum))?;
    if shared.link().is_some() {
        return Err(LocalTrustIssue::Invalid);
    }
    shared
        .verify_entries()
        .map_err(|_| LocalTrustIssue::Invalid)?;
    let mut deleted = HashSet::new();
    let mut replaced = HashSet::new();
    if let Some(bitmaps) = &link.bitmaps {
        bitmaps
            .delete
            .for_each_set_bit(|position| {
                (position < shared.entries().len()).then(|| {
                    deleted.insert(position);
                })
            })
            .ok_or(LocalTrustIssue::Invalid)?;
        bitmaps
            .replace
            .for_each_set_bit(|position| {
                (position < shared.entries().len() && !deleted.contains(&position)).then(|| {
                    replaced.insert(position);
                })
            })
            .ok_or(LocalTrustIssue::Invalid)?;
    }
    if replaced.len() > state.entries().len()
        || state.entries()[..replaced.len()]
            .iter()
            .any(|entry| !entry.path(&state).is_empty())
    {
        return Err(LocalTrustIssue::Invalid);
    }
    for position in 0..shared.entries().len() {
        if !deleted.contains(&position) {
            out.add(&shared, position)?;
        }
    }
    for position in replaced.len()..state.entries().len() {
        out.add(&state, position)?;
    }
    Ok(out)
}

/// Decodes only the bytes already read within the limit and verifies nonzero checksums. Accepts
/// zero checksums according to Git's index.skipHash convention.
fn decode(
    data: &[u8],
    hash: Kind,
    expected: Option<gix_index::hash::ObjectId>,
) -> Result<State, LocalTrustIssue> {
    let (state, checksum) = State::from_bytes(
        data,
        State::new(hash).timestamp(),
        hash,
        gix_index::decode::Options {
            thread_limit: Some(1),
            alloc_limit_bytes: Some(metadata::INDEX_BYTES),
            expected_checksum: expected,
            ..Default::default()
        },
    )
    .map_err(|_| LocalTrustIssue::Invalid)?;
    if let Some(checksum) = checksum {
        let end = data
            .len()
            .checked_sub(hash.len_in_bytes())
            .ok_or(LocalTrustIssue::Invalid)?;
        let mut hasher = gix_index::hash::hasher(hash);
        hasher.update(&data[..end]);
        if hasher
            .try_finalize()
            .map_err(|_| LocalTrustIssue::Invalid)?
            != checksum
        {
            return Err(LocalTrustIssue::Invalid);
        }
    }
    Ok(state)
}

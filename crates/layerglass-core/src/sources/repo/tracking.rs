//! Shares Git tracking status within each scan. The cache lives only in Builder. Git files stay out
//! of reports, displayed text, and search. Ordinary repositories and .git pointer files use the
//! same repository discovery in the metadata module. Worktrees read shared configuration through
//! commondir.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{index, metadata};
use crate::fs::paths::Roots;
use crate::model::LocalTrustIssue;

/// The result of reading an index during this scan. Caches errors too so decisions stay consistent
/// throughout the scan.
struct Cached {
    /// Tracked paths and the repository's case sensitivity rules.
    value: Result<(index::Index, bool), LocalTrustIssue>,
    /// Git files that affect this result, including missing files that could appear later.
    watched: Vec<PathBuf>,
}

#[cfg(test)]
#[path = "../../../tests/unit/sources/repo/tracking.rs"]
mod tests;

/// Reads each Git index only once per scan.
#[derive(Default)]
pub(crate) struct TrackingCache {
    /// Maps the index path in the actual Git directory to its result.
    indexes: HashMap<PathBuf, Cached>,
}

impl TrackingCache {
    /// Checks whether Git tracks the original path and returns the metadata paths to watch for
    /// automatic refresh.
    pub(crate) fn check(
        &mut self,
        roots: &Roots,
        file: &Path,
    ) -> (Result<bool, LocalTrustIssue>, Vec<PathBuf>) {
        let mut watched = Vec::new();
        let result = self.lookup(roots, file, &mut watched);
        (result, watched)
    }

    /// Finds the repository containing the file and looks up its repository-relative path in the
    /// cached index.
    fn lookup(
        &mut self,
        roots: &Roots,
        file: &Path,
        watched: &mut Vec<PathBuf>,
    ) -> Result<bool, LocalTrustIssue> {
        let Some((root, git)) = metadata::repository(roots, file, watched)? else {
            return Ok(false);
        };
        let index_path = git.join("index");
        let cached = self.indexes.entry(index_path.clone()).or_insert_with(|| {
            let mut watched = Vec::new();
            let value = (|| {
                let common = metadata::common(roots, &git, &mut watched)?;
                let config = common.join("config");
                watched.push(config.clone());
                let config = metadata::text(roots, &config)?.unwrap_or_default();
                let (hash, ignore_case) = metadata::configuration(&config)?;
                Ok((
                    index::read(roots, &index_path, hash, &mut watched)?,
                    ignore_case,
                ))
            })();
            Cached { value, watched }
        });
        watched.extend(cached.watched.iter().cloned());
        let (index, ignore_case) = cached.value.as_ref().map_err(|reason| *reason)?;
        let path = file
            .strip_prefix(root)
            .map_err(|_| LocalTrustIssue::Invalid)?;
        index.contains(path.as_os_str().as_encoded_bytes(), *ignore_case)
    }
}

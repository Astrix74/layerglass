//! On retry, detects changes only against file versions from the start of the current attempt. Undo
//! always uses the first saved originals.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;

use layerglass_core::{Roots, local_path};
use rusqlite::Connection;

use super::{Record, files};
use crate::{Acceptance, ReviewError};

/// Compares versions from the start of this attempt only in memory. Checks new backups directly
/// against the originals. For files edited again, keeps a separate hash of contents and
/// permissions.
#[derive(Default)]
pub(crate) struct Attempt {
    pub also: Vec<PathBuf>,
    /// Paths the tool reported and whether each registration has been saved to disk.
    pub reported: HashMap<PathBuf, bool>,
    hash: RandomState,
    previous: HashMap<PathBuf, Option<u64>>,
}

impl Attempt {
    /// Registers files mentioned in progress updates before comparing versions. Reuses
    /// registrations already saved to disk.
    pub(crate) fn reconcile(
        &self,
        db: &Connection,
        roots: &Roots,
        acceptance: &Acceptance,
    ) -> Result<(), ReviewError> {
        if self.reported.values().all(|saved| *saved) {
            return Ok(());
        }
        let id = &acceptance.suggestion;
        let mut records = Record::list(db, id)?;
        for (name, saved) in &self.reported {
            if *saved {
                continue;
            }
            let path = acceptance.folder.join(name);
            let target = super::safe_report(&path)
                .then(|| local_path(&path).ok())
                .flatten();
            let mut found = false;
            for record in &mut records {
                if !files::same_file(&path, target.as_deref(), &record.path, &record.target, true) {
                    continue;
                }
                found = true;
                if !record.reported || record.verified {
                    record.reported = true;
                    record.verified = false;
                    record.difference = None;
                    record.save(db, id)?;
                }
            }
            if !found {
                super::edited(db, roots, acceptance, name)?;
            }
        }
        Ok(())
    }

    /// Returns true for files carried over from an earlier attempt.
    pub(super) fn includes(&self, file: &Record) -> bool {
        self.previous.contains_key(&file.path)
    }

    /// Earlier changes alone don't count as work in this attempt. An old record with no original
    /// and no readable starting version can't prove a new change.
    pub(super) fn changed(&self, file: &Record) -> bool {
        match self.previous.get(&file.path) {
            Some(Some(start)) => *start != self.hash.hash_one(&file.after),
            Some(None) => false,
            None => !file.backed || file.before != file.after,
        }
    }
}

/// Checks for separate user edits when a retry is queued and again when work begins. Only the
/// version captured when work begins determines what changed during this attempt.
pub(crate) fn retry(db: &Connection, id: &str) -> Result<Attempt, ReviewError> {
    let mut attempt = Attempt::default();
    // If the set still contains unverified changes, prompt the user to handle the entire set before
    // considering later edits to individual files.
    let mut records = Record::for_retry(db, id)?;
    records.sort_by_key(|record| record.verified);
    for record in records {
        let version = if record.backed {
            let current = files::read(&record.path, &record.target);
            if !record.verified && current.as_ref().ok() != Some(&record.before) {
                return Err(ReviewError::UndoFirst);
            }
            let current = current?;
            if current != record.before && current != record.after {
                return Err(ReviewError::FileChanged { path: record.shown });
            }
            Some(current)
        } else if record.target.as_os_str().is_empty() {
            None
        } else {
            // An extra path reported by the tool may no longer be readable. Keep the record showing
            // that the change can't be undone.
            files::read(&record.path, &record.target).ok()
        };
        attempt
            .previous
            .insert(record.path, version.map(|v| attempt.hash.hash_one(v)));
    }
    Ok(attempt)
}

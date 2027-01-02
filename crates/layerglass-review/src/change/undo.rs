//! Check all files before undoing a change. Let the user resolve conflicts and check again at write
//! time.

use std::hash::{BuildHasher, Hash, Hasher, RandomState};

use layerglass_core::mask;
use rusqlite::Connection;

use super::difference;
use super::files::{self, Current, Version};
use super::records::Record;
use crate::ReviewError;
use crate::model::{ChangedFile, Conflicts, UndoConflicts, UndoState};

/// The result to write. Retains the version seen during the check to avoid overwriting subsequent
/// edits.
struct Restore {
    file: Record,
    current: Current,
    wanted: Option<Version>,
}

/// Uses the version after the change as the common ancestor. Merges permissions and contents
/// separately. The user resolves conflicts between file creation or deletion and later edits.
fn merge(file: &Record, current: &Option<Version>) -> Option<Option<Version>> {
    if current == &file.after || current == &file.before {
        return Some(file.before.clone());
    }
    let original = file.before.as_ref()?;
    let applied = file.after.as_ref()?;
    let later = current.as_ref()?;
    let mode = if later.mode == applied.mode {
        original.mode
    } else if applied.mode == original.mode || later.mode == original.mode {
        later.mode
    } else {
        return None;
    };
    let is_text = |version: &Version| {
        !version.bytes.contains(&0) && std::str::from_utf8(&version.bytes).is_ok()
    };
    let bytes = if later.bytes == applied.bytes || later.bytes == original.bytes {
        original.bytes.clone()
    } else if applied.bytes == original.bytes {
        later.bytes.clone()
    } else if is_text(original) && is_text(applied) && is_text(later) {
        diffy::merge_bytes(&applied.bytes, &later.bytes, &original.bytes).ok()?
    } else {
        // A line-by-line merge would corrupt a binary file. Let the user decide when both sides
        // have changed.
        return None;
    };
    Some(Some(Version { bytes, mode }))
}

/// Only versions verified during this change qualify for automatic merging. Ask the user to confirm
/// first if the current file is unreadable or the change is unverified.
fn compare(file: &Record, current: &Current) -> Option<Option<Version>> {
    match current {
        Current::Read(version) if file.verified => merge(file, version),
        _ => None,
    }
}

/// If the current version is unreadable, show the reason without treating the file as empty.
fn present(file: &Record, current: &Current) -> ChangedFile {
    match current {
        Current::Read(version) => difference(file, version.as_ref()),
        Current::Unreadable { detail, .. } => ChangedFile {
            path: file.shown.clone(),
            before: file.state_before(),
            ours: false,
            diff: detail.clone(),
            added: 0,
            removed: 0,
            undo: UndoState::NoBackup,
        },
    }
}

/// Always compare the original with the current version when showing a conflict. The diff the user
/// last saw may be stale.
fn conflict(file: &Record, current: &Current) -> ChangedFile {
    let mut diff = present(file, current);
    diff.undo = UndoState::Conflict {
        diff: diff.diff.clone(),
    };
    diff
}

/// Recomputes the diff for unverified changes on each query. For verified changes, keeps the
/// recorded diff and checks separately whether undo can still proceed automatically.
pub(crate) fn inspect(db: &Connection, id: &str) -> Result<Vec<ChangedFile>, ReviewError> {
    let mut changes = Vec::new();
    for file in Record::list(db, id)? {
        if !file.planned && !file.reported {
            continue;
        }
        if !file.backed {
            // Older records may count every line in a file without a backup as an addition.
            changes.push(difference(&file, None));
            continue;
        }
        let current = files::current(&file.path, &file.target);
        let mut diff = match &current {
            Ok(current) if !file.verified && file.original(current) => continue,
            Ok(current) if !file.verified => {
                changes.push(conflict(&file, current));
                continue;
            }
            _ => file.difference.clone().unwrap_or_else(|| ChangedFile {
                path: file.shown.clone(),
                before: file.state_before(),
                ours: false,
                diff: String::new(),
                added: 0,
                removed: 0,
                undo: UndoState::NoBackup,
            }),
        };
        diff.before = file.state_before();
        diff.ours = file.verified && matches!(&current, Ok(Current::Read(v)) if *v == file.after);
        diff.undo = match current {
            Err(error) => UndoState::Unavailable {
                detail: mask(&error.to_string()),
            },
            Ok(current) => match compare(&file, &current) {
                None => conflict(&file, &current).undo,
                Some(wanted) if matches!(&current, Current::Read(v) if *v == wanted) => {
                    UndoState::AlreadyBack
                }
                Some(_) => UndoState::Ready,
            },
        };
        changes.push(diff);
    }
    Ok(changes)
}

/// The first transaction either returns only the conflicts or marks the files awaiting restoration
/// as unverified.
pub(crate) enum Undo {
    Ask(UndoConflicts),
    Ready(Restoration),
}

/// Once the entire set has been checked, some files need only their records removed. Others must be
/// written back to disk.
pub(crate) struct Restoration {
    settled: Vec<Record>,
    writes: Vec<Restore>,
}

/// Checks the entire set first. Ask again about new conflicts and files that changed while awaiting
/// confirmation. Write nothing until the user has resolved every conflict.
pub(crate) fn prepare_undo(
    db: &Connection,
    id: &str,
    conflicts: Conflicts,
    seed: &RandomState,
) -> Result<Undo, ReviewError> {
    let mut blocked = Vec::new();
    let mut safe = 0u32;
    // Records are sorted by path. Each window receives a token valid only for this suggestion's
    // exact set of conflicts.
    let mut versions = seed.build_hasher();
    id.hash(&mut versions);
    let mut writes = Vec::new();
    let mut settled = Vec::new();
    let records = Record::list(db, id)?;
    // If a retry restores every file to its original state, cleanup has already cleared the
    // records. Undo only needs to reopen the suggestion.
    let mut can_undo = records.is_empty();
    for file in records {
        if !file.backed || (!file.planned && !file.reported) {
            continue;
        }
        can_undo = true;
        let current =
            files::current(&file.path, &file.target).map_err(|error| ReviewError::CannotUndo {
                path: file.shown.clone(),
                detail: mask(&error.to_string()),
            })?;
        if file.original(&current) {
            settled.push(file);
            continue;
        }
        let automatic = compare(&file, &current);
        let can_restore = automatic.is_some();
        let wanted = if let Some(version) = automatic {
            version
        } else {
            (&file.path, &file.target, &file.before, &current).hash(&mut versions);
            blocked.push(conflict(&file, &current));
            if !matches!(conflicts, Conflicts::Restore { .. }) {
                settled.push(file);
                continue;
            }
            file.before.clone()
        };
        if matches!(&current, Current::Read(value) if *value == wanted) {
            settled.push(file);
        } else {
            safe = safe.saturating_add(u32::from(can_restore));
            writes.push(Restore {
                file,
                current,
                wanted,
            });
        }
    }
    if !can_undo {
        return Err(ReviewError::Unknown);
    }
    if !blocked.is_empty() {
        let seen = format!("{:016x}", versions.finish());
        let confirmed = match conflicts {
            Conflicts::Ask => false,
            Conflicts::Restore { seen: shown } | Conflicts::Keep { seen: shown } => shown == seen,
        };
        if !confirmed {
            return Ok(Undo::Ask(UndoConflicts {
                files: blocked,
                seen,
                safe,
            }));
        }
    }
    let mut mark = db.prepare("UPDATE changes SET verified=0 WHERE suggestion=?1 AND path=?2")?;
    for write in &writes {
        mark.execute((id, write.file.path.to_str()))?;
    }
    Ok(Undo::Ready(Restoration { settled, writes }))
}

impl Restoration {
    /// Writes files only after the transaction commits the flags. If a write fails, keep that file
    /// marked as unverified and restore the previous verification status of files still awaiting a
    /// write.
    pub(crate) fn apply(self, db: &Connection, id: &str) -> Result<(), ReviewError> {
        let mut remove = db.prepare("DELETE FROM changes WHERE suggestion=?1 AND path=?2")?;
        for file in self.settled {
            files::remove_folders(&file.target, &file.folders);
            remove.execute((id, file.path.to_str()))?;
        }
        let mut writes = self.writes.into_iter();
        while let Some(write) = writes.next() {
            let file = write.file;
            if let Err(error) = files::replace(
                &file.path,
                &file.target,
                &write.current,
                write.wanted.as_ref(),
            ) {
                for pending in writes.filter(|w| w.file.verified) {
                    db.execute(
                        "UPDATE changes SET verified=1 WHERE suggestion=?1 AND path=?2",
                        (id, pending.file.path.to_str()),
                    )?;
                }
                return Err(ReviewError::CannotUndo {
                    path: file.shown,
                    detail: mask(&error.to_string()),
                });
            }
            files::remove_folders(&file.target, &file.folders);
            remove.execute((id, file.path.to_str()))?;
        }
        db.execute("DELETE FROM changes WHERE suggestion=?1", [id])?;
        Ok(())
    }
}

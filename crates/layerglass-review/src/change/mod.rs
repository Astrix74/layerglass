//! Before editing, backs up all planned files and as many other registered files as possible.
//! Normal completion checks only planned and reported files. An interruption also requires checking
//! the other backups.

mod attempt;
mod difference;
mod files;
mod records;
mod undo;

use std::path::{Component, Path};

use layerglass_core::{Roots, local_path, mask, sensitive};
use rusqlite::Connection;

use crate::model::{ChangedFile, PlannedFile, UndoState};
use crate::{Acceptance, ReviewError};
pub(crate) use attempt::{Attempt, retry};
use files::Version;
pub(crate) use files::{Allowed, planned, within_selection};
use records::Record;
pub(crate) use undo::{Undo, inspect, prepare_undo};

/// Backs up suggestion targets and files registered by the tool. On retry, preserves earlier
/// changes that haven't been undone to avoid overwriting the original backups.
pub(crate) fn backup(
    db: &Connection,
    roots: &Roots,
    acceptance: &Acceptance,
    files: &[PlannedFile],
) -> Result<Attempt, ReviewError> {
    let id = &acceptance.suggestion;
    let folder = &acceptance.folder;
    discard_unused(db, id)?;
    let mut attempt = retry(db, id)?;
    let root = local_path(folder)?;
    let allowed = Allowed {
        own: &acceptance.own_files,
        places: &acceptance.agent.places,
    };
    let plans = files.iter().map(|file| {
        planned(roots, folder, acceptance.reach, &file.path, allowed)
            .map(|path| (path, true))
            .ok_or(ReviewError::Unknown)
    });
    let own = acceptance
        .own_files
        .iter()
        .map(|path| Ok((path.clone(), false)));
    let mut locations = Record::locations(db, id)?;
    for file in plans.chain(own) {
        let (path, planned) = file?;
        let target = match local_path(&path) {
            Ok(target) => target,
            Err(_) if !planned => continue,
            Err(error) => return Err(error.into()),
        };
        if planned && !target.starts_with(&root) {
            let parent = files::existing_folder(&target).ok_or(ReviewError::Unknown)?;
            if !attempt.also.iter().any(|p| p == parent) {
                attempt.also.push(parent.to_owned());
            }
        }
        if let Some((saved, _)) = locations.iter().find(|(saved, previous)| {
            files::same_file(&path, Some(&target), saved, previous, false)
        }) {
            if planned {
                db.execute(
                    "UPDATE changes SET planned=1, verified=0, difference=NULL WHERE suggestion=?1 AND path=?2",
                    (id, saved.to_str()),
                )?;
            }
            continue;
        }
        let shown = shown(
            roots,
            folder,
            &path,
            acceptance.reach == crate::model::Reach::Project,
        );
        let before = match files::read(&path, &target) {
            Ok(before) => before,
            Err(_) if !planned => continue,
            Err(error) => return Err(error.into()),
        };
        locations.push((path.clone(), target.clone()));
        Record {
            folders: Vec::new(),
            new_folders: files::missing_folders(&target),
            path,
            target,
            shown,
            planned,
            reported: false,
            backed: true,
            verified: false,
            before,
            after: None,
            difference: None,
        }
        .save(db, id)?;
    }
    Ok(attempt)
}

/// Shows project files with relative paths. For other locations, uses the same abbreviations as the
/// configuration module.
fn shown(roots: &Roots, folder: &Path, path: &Path, relative: bool) -> String {
    if relative && let Ok(path) = path.strip_prefix(folder) {
        return mask(&path.to_string_lossy());
    }
    roots.display(path)
}

/// A path the tool reports may contain sensitive information or lead outside the directory. Check
/// it before using it to locate the actual file.
fn safe_report(path: &Path) -> bool {
    !path.components().any(|part| part == Component::ParentDir)
        && !sensitive(path)
        && mask(&path.to_string_lossy()) == path.to_string_lossy()
}

/// Records each edit immediately. If the tool reports a path outside the backup set, record the
/// edit without reading unfamiliar files outside the working directory.
pub(crate) fn edited(
    db: &Connection,
    roots: &Roots,
    acceptance: &Acceptance,
    name: &Path,
) -> Result<(), ReviewError> {
    let id = &acceptance.suggestion;
    let folder = &acceptance.folder;
    let path = folder.join(name);
    let shown = shown(
        roots,
        folder,
        &path,
        acceptance.reach == crate::model::Reach::Project,
    );
    let safe = safe_report(&path);
    let target = safe.then(|| local_path(&path).ok()).flatten();
    let mut found = false;
    for (saved, previous) in Record::locations(db, id)? {
        if files::same_file(&path, target.as_deref(), &saved, &previous, true) {
            db.execute(
                "UPDATE changes SET reported=1,verified=0,difference=NULL WHERE suggestion=?1 AND path=?2",
                (id, saved.to_str()),
            )?;
            found = true;
        }
    }
    if !found {
        let root = local_path(folder)?;
        let target = target
            .filter(|real| real.starts_with(root.as_path()) && !sensitive(real))
            .unwrap_or_default();
        let path = if safe { path } else { shown.clone().into() };
        Record {
            path,
            target,
            shown,
            planned: false,
            reported: true,
            backed: false,
            verified: false,
            before: None,
            after: None,
            difference: None,
            folders: Vec::new(),
            new_folders: 0,
        }
        .save(db, id)?;
    }
    Ok(())
}

/// Excludes files that were neither planned nor reported by the tool from normal cleanup and the
/// next retry.
fn discard_unused(db: &Connection, id: &str) -> Result<(), ReviewError> {
    db.execute(
        "DELETE FROM changes WHERE suggestion=?1 AND planned=0 AND reported=0",
        [id],
    )?;
    Ok(())
}

/// When the tool explicitly reports making no edits, someone else may have changed files in the
/// plan. Keep the initial unverified flag on any backups we retain.
pub(crate) fn declined(db: &Connection, id: &str) -> Result<(), ReviewError> {
    discard_unused(db, id)?;
    release_originals(db, id)?;
    Ok(())
}

/// Records the change count when editing ends. If verification fails, records the reason
/// separately.
#[derive(Default)]
pub(crate) struct Completion {
    pub count: usize,
    pub files: Vec<String>,
    pub unverified: Option<String>,
}

/// Once editing ends, commits the resulting versions, diffs, and verification flags in one
/// transaction. If a read fails, keeps the original so the user can decide what to do.
pub(crate) fn finish(
    db: &Connection,
    id: &str,
    attempt: &Attempt,
    interrupted: bool,
) -> Result<Completion, ReviewError> {
    if !interrupted {
        discard_unused(db, id)?;
    }
    let mut result = Completion::default();
    for mut file in Record::list(db, id)? {
        if !file.planned && !file.reported {
            recover_unreported(db, id, file)?;
            continue;
        }
        if file.verified {
            continue;
        }
        match files::read(&file.path, &file.target) {
            Ok(after) => file.after = after,
            Err(error) => {
                if file.backed {
                    result
                        .unverified
                        .get_or_insert_with(|| mask(&error.to_string()));
                }
                if !attempt.includes(&file) {
                    result.count += 1;
                }
                continue;
            }
        }
        if attempt.changed(&file) {
            result.count += 1;
            if file.backed && file.before != file.after {
                result.files.push(file.shown.clone());
            }
        }
        if !file.backed || file.before != file.after {
            if !attempt.includes(&file) && file.backed && file.after.is_some() {
                file.folders = files::created_folders(&file.target, file.new_folders);
            }
            file.verified = true;
            file.difference = Some(difference(&file, file.after.as_ref()));
            file.save(db, id)?;
            continue;
        }
        db.execute(
            "DELETE FROM changes WHERE suggestion=?1 AND path=?2",
            (id, file.path.to_str()),
        )?;
    }
    Ok(result)
}

/// If the tool had no time to report an edit, discard the backup only after confirming that the
/// file matches the original. Otherwise, ask the user to confirm.
fn recover_unreported(db: &Connection, id: &str, mut file: Record) -> Result<(), ReviewError> {
    if files::current(&file.path, &file.target).is_ok_and(|current| file.original(&current)) {
        db.execute(
            "DELETE FROM changes WHERE suggestion=?1 AND path=?2",
            (id, file.path.to_str()),
        )?;
    } else {
        file.reported = true;
        file.verified = false;
        file.save(db, id)?;
    }
    Ok(())
}

/// When the app restarts, checks files backed up in advance but never registered as edited before
/// deciding whether the entire set has been restored.
pub(crate) fn recover(db: &Connection, id: &str) -> Result<Option<String>, ReviewError> {
    for file in Record::list(db, id)? {
        if !file.planned && !file.reported {
            recover_unreported(db, id, file)?;
        }
    }
    release_originals(db, id)
}

/// On restart or reopening, deletes backups and returns `None` only when all planned and reported
/// files match their originals. Otherwise keeps the records and returns an error detail or an empty
/// string for pending changes.
pub(crate) fn release_originals(db: &Connection, id: &str) -> Result<Option<String>, ReviewError> {
    let mut pending = false;
    let records = Record::list(db, id)?;
    for file in &records {
        if !file.planned && !file.reported {
            continue;
        }
        if !file.backed {
            pending = true;
            continue;
        }
        match files::current(&file.path, &file.target) {
            Ok(files::Current::Unreadable { detail, .. }) => return Ok(Some(detail)),
            Ok(current) => pending |= !file.original(&current),
            Err(error) => return Ok(Some(mask(&error.to_string()))),
        }
    }
    if pending {
        return Ok(Some(String::new()));
    }
    for file in records {
        files::remove_folders(&file.target, &file.folders);
    }
    db.execute("DELETE FROM changes WHERE suggestion=?1", [id])?;
    Ok(None)
}

/// Masks each complete configuration before comparing them so partial diff context cannot expose
/// values that span multiple lines.
fn difference(file: &Record, after: Option<&Version>) -> ChangedFile {
    if !file.backed {
        return ChangedFile {
            path: file.shown.clone(),
            before: file.state_before(),
            ours: false,
            diff: String::new(),
            added: 0,
            removed: 0,
            undo: UndoState::NoBackup,
        };
    }
    let (mut diff, added, removed) = match difference::render(file, after) {
        Some((before, now)) => difference::patch(&before, &now),
        // We cannot identify secrets in binary content, so report only that the files differ, much
        // as Git does.
        _ if file.before.as_ref().map(|v| &v.bytes) != after.map(|v| &v.bytes) => {
            ("Binary files differ\n".to_owned(), 0, 0)
        }
        _ => (String::new(), 0, 0),
    };
    if file.before.as_ref().map(|v| v.mode) != after.map(|v| v.mode) {
        let mode = |v: Option<&Version>| {
            v.map_or_else(|| "/dev/null".into(), |v| format!("{:04o}", v.mode))
        };
        diff = format!(
            "old mode {}\nnew mode {}\n{diff}",
            mode(file.before.as_ref()),
            mode(after)
        );
    }
    ChangedFile {
        path: file.shown.clone(),
        before: file.state_before(),
        ours: file.verified && file.after.as_ref() == after,
        diff,
        added,
        removed,
        undo: UndoState::Ready,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/change.rs"]
mod tests;

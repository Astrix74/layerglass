//! Each suggestion keeps only the files it affects. Store the raw bytes and permissions before and
//! after the edit, and save the masked text of the diff separately.

use rusqlite::{Connection, Row, params};
use std::path::PathBuf;

use super::files::{Current, Folder, Version};
use crate::ReviewError;
use crate::model::{ChangedFile, FileBefore};

/// The original path and actual write destination for a backup. Extra files the tool reports may
/// have no backup.
#[derive(Clone)]
pub(super) struct Record {
    pub path: PathBuf,
    pub target: PathBuf,
    pub shown: String,
    pub planned: bool,
    pub reported: bool,
    pub backed: bool,
    /// A version can serve as the base for a three-way merge only if we verify and commit it after
    /// the tool exits, during the same run.
    pub verified: bool,
    pub before: Option<Version>,
    pub after: Option<Version>,
    pub difference: Option<ChangedFile>,
    /// The number of parent directories that did not yet exist at backup time.
    pub new_folders: u32,
    pub folders: Vec<Folder>,
}

impl Record {
    /// Distinguishes an existing file, a new file, and a file with no backup.
    pub fn state_before(&self) -> FileBefore {
        if !self.backed {
            FileBefore::Unknown
        } else if self.before.is_some() {
            FileBefore::Existing
        } else {
            FileBefore::Missing
        }
    }

    /// Restoring requires no write if both contents and permissions match the original or if the
    /// file was absent originally and is still absent.
    pub(super) fn original(&self, current: &Current) -> bool {
        self.backed && matches!(current, Current::Read(version) if version == &self.before)
    }

    /// Saves the file and its diff in the same transaction.
    pub fn save(&self, db: &Connection, id: &str) -> Result<(), ReviewError> {
        db.execute("INSERT OR REPLACE INTO changes
            (suggestion,path,target,shown,planned,reported,backed,before,before_mode,after,after_mode,difference,verified,new_folders,folders)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![id,self.path.to_str(),self.target.to_str(),self.shown,self.planned,self.reported,self.backed,
                self.before.as_ref().map(|v|&v.bytes), self.before.as_ref().map(|v|v.mode),
                self.after.as_ref().map(|v|&v.bytes), self.after.as_ref().map(|v|v.mode),
                self.difference.as_ref().map(serde_json::to_string).transpose()?, self.verified, self.new_folders, serde_json::to_string(&self.folders)?])?;
        Ok(())
    }

    /// Fetches only the original paths and actual destinations when registering a path to avoid
    /// repeatedly loading the contents of every backup.
    pub(super) fn locations(
        db: &Connection,
        id: &str,
    ) -> Result<Vec<(PathBuf, PathBuf)>, ReviewError> {
        let mut query = db.prepare("SELECT path,target FROM changes WHERE suggestion=?1")?;
        let rows = query.query_map([id], |r| {
            Ok((
                PathBuf::from(r.get::<_, String>(0)?),
                PathBuf::from(r.get::<_, String>(1)?),
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Returns the files for one change. Read backups only to compare files, view diffs, or undo
    /// changes.
    pub fn list(db: &Connection, id: &str) -> Result<Vec<Self>, ReviewError> {
        Self::load(db, id, true)
    }

    /// A retry compares only files in the plan or reported by the tool. It skips the original
    /// contents of other files backed up in advance.
    pub(super) fn for_retry(db: &Connection, id: &str) -> Result<Vec<Self>, ReviewError> {
        Self::load(db, id, false)
    }

    /// Recovery includes files backed up in advance because an interruption may prevent the tool
    /// from reporting edits.
    fn load(db: &Connection, id: &str, include_unused: bool) -> Result<Vec<Self>, ReviewError> {
        let mut query = db.prepare("SELECT path,target,shown,planned,reported,backed,before,before_mode,after,after_mode,difference,verified,new_folders,folders
            FROM changes WHERE suggestion=?1 AND (?2 OR planned OR reported) ORDER BY path")?;
        let mut rows = query.query((id, include_unused))?;
        let mut files = Vec::new();
        while let Some(row) = rows.next()? {
            files.push(Self {
                path: PathBuf::from(row.get::<_, String>(0)?),
                target: PathBuf::from(row.get::<_, String>(1)?),
                shown: row.get(2)?,
                planned: row.get(3)?,
                reported: row.get(4)?,
                backed: row.get(5)?,
                verified: row.get(11)?,
                new_folders: row.get(12)?,
                folders: row
                    .get::<_, Option<String>>(13)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?
                    .unwrap_or_default(),
                before: version(row, 6)?,
                after: version(row, 8)?,
                difference: row
                    .get::<_, Option<String>>(10)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
            });
        }
        Ok(files)
    }
}

/// Bytes and permissions must both be present or both be absent. Never treat a damaged backup as a
/// newly created file.
fn version(row: &Row<'_>, index: usize) -> Result<Option<Version>, ReviewError> {
    match (row.get(index)?, row.get(index + 1)?) {
        (Some(bytes), Some(mode)) => Ok(Some(Version { bytes, mode })),
        (None, None) => Ok(None),
        _ => Err(ReviewError::DatabaseDamaged),
    }
}

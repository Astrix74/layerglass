//! Windows read suggestions and progress from memory. Writes share one connection and publish
//! changes after commit. If saving fails, the failure can still appear in memory.

mod database;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};

use layerglass_core::model::FailureReason;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::ReviewError;
use crate::model::{
    ReviewPlace, ReviewRun, ReviewWindow, RunState, Schedule, Suggestion, SuggestionStatus,
};

/// A suggestion and the directories used to verify its plan. These directories are checked again
/// against the snapshot before the change is applied.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// The ID of the first suggestion in this series. For the first suggestion, this is its own ID.
    pub first: String,
    pub suggestion: Suggestion,
    pub visible: bool,
    pub project: Option<PathBuf>,
    /// The actual directory at review time for each project cited as evidence. The project ID may
    /// be based on the symbolic link's path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub evidence_roots: BTreeMap<String, PathBuf>,
    pub home: PathBuf,
    /// The user has edited, switched, or restored the draft, or asked the tool to revise it. Later
    /// reviews can only add evidence. They can't overwrite the selected scope or plan.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revised: bool,
}

impl Entry {
    /// Older records store only the directory originally preferred. Merging or switching projects
    /// must preserve that directory as well.
    pub(crate) fn evidence_folders(&self) -> BTreeMap<String, PathBuf> {
        let mut folders = self.evidence_roots.clone();
        if let (Some(project), Some(folder)) = (&self.suggestion.project, &self.project) {
            folders
                .entry(project.id.clone())
                .or_insert_with(|| folder.clone());
        }
        folders
    }

    /// Once the user explicitly chooses a project for a draft, it can't be merged into a suggestion
    /// for the same issue in another project.
    pub(crate) fn revised_project(&self) -> Option<&str> {
        if self.revised && self.suggestion.reach == crate::model::Reach::Project {
            Some(&self.suggestion.project.as_ref()?.id)
        } else {
            None
        }
    }
}

/// The record persists after the review finishes. A successful review that produces suggestions
/// takes no space on the page.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct History {
    pub run: ReviewRun,
    /// Keeps the storage location used by released versions and supplies the interval to the run
    /// record on load.
    pub window: Option<ReviewWindow>,
    pub visible: bool,
    pub suggestions: Vec<String>,
    /// Items in `suggestions` first shown to the user when this review finished. Excludes items
    /// still hidden. Older records don't make this distinction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    /// Items in `suggestions` already on the list before this review.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updated: Vec<String>,
    /// The order in which successful reviews finished within this scope. Older records and
    /// unsuccessful reviews have no sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<u64>,
    /// Without coverage data, a review can't establish which messages were sent.
    #[serde(default)]
    pub coverage: BTreeMap<String, crate::coverage::Coverage>,
    /// An explicit retry can still identify the previous record even if session selection failed.
    #[serde(default)]
    pub retry_of: Option<String>,
}

/// The automatic review schedule and the time of the latest attempt.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Timing {
    pub client: Option<String>,
    pub schedule: Schedule,
    /// The time the schedule was enabled or last ran, used to determine when it's due.
    pub last: i64,
    /// The cutoff for the last successful review or the last check that confirmed there were no new
    /// messages.
    pub through: i64,
}

/// Keeps active records in memory without retaining backups or complete sessions.
#[derive(Clone, Default)]
pub(crate) struct Book {
    pub runs: BTreeMap<String, Arc<History>>,
    pub entries: BTreeMap<String, Arc<Entry>>,
    pub schedules: HashMap<ReviewPlace, Timing>,
}

/// Holds the connection and file lock together. Releases them in order when the module closes
/// without waiting for all windows to drop their references.
struct Database {
    connection: Connection,
    _lock: std::fs::File,
}

/// Orders writes within the app while allowing reads to proceed without waiting for backups to
/// reach disk.
pub(crate) struct Store {
    db: Mutex<Option<Database>>,
    book: RwLock<Book>,
}

impl Store {
    /// Reads all records before starting recovery so an empty list can't replace damaged data.
    pub fn open(folder: &Path) -> Result<Self, ReviewError> {
        let (db, lock, book) = database::open(folder)?;
        Ok(Self {
            db: Mutex::new(Some(Database {
                connection: db,
                _lock: lock,
            })),
            book: RwLock::new(book),
        })
    }

    /// Retains the list of unfinished tasks during change recovery. After comparing backups,
    /// commits the results and the interrupted status together.
    pub fn interrupt(
        &self,
        now: i64,
        mut recover: impl FnMut(&Connection, &str) -> Result<Option<String>, ReviewError>,
    ) -> Result<(), ReviewError> {
        self.write(|book, tx| {
            let mut interrupted_runs = Vec::new();
            for item in book.runs.values_mut() {
                if matches!(item.run.state, RunState::Running { .. }) {
                    interrupted_runs.push(item.run.id.clone());
                    Arc::make_mut(item).run.state = RunState::Failed {
                        reason: FailureReason::Interrupted,
                        detail: String::new(),
                    };
                }
            }
            for id in interrupted_runs {
                book.finish_review(&id);
            }
            let mut query =
                tx.prepare("SELECT DISTINCT suggestion FROM changes WHERE verified=0")?;
            let pending = query
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<HashSet<String>>>()?;
            let mut restored = Vec::new();
            for (id, item) in &mut book.entries {
                if item.suggestion.talking()
                    && let Some(turn) = Arc::make_mut(item).suggestion.turns.last_mut()
                {
                    turn.status = crate::model::TurnStatus::Failed {
                        reason: FailureReason::Interrupted,
                        detail: String::new(),
                    };
                }
                let interrupted =
                    matches!(item.suggestion.status, SuggestionStatus::Changing { .. });
                if interrupted || pending.contains(id) {
                    let before = tx.total_changes();
                    let detail = recover(tx, id)?;
                    if tx.total_changes() != before {
                        let s = &mut Arc::make_mut(item).suggestion;
                        s.revision = s.revision.saturating_add(1);
                    }
                    if interrupted {
                        Arc::make_mut(item).suggestion.status = SuggestionStatus::Failed {
                            reason: FailureReason::Interrupted,
                            detail: detail.unwrap_or_default(),
                            files: Vec::new(),
                            files_known: true,
                        };
                    } else if detail.is_none()
                        && matches!(item.suggestion.status, SuggestionStatus::Changed { .. })
                    {
                        restored.push(id.clone());
                    }
                }
            }
            for id in restored {
                book.reopen(&id, now)?;
            }
            Ok(())
        })
    }

    /// Handles the failure in a write transaction first. If saving fails, reacquires the write lock
    /// and updates memory using the latest state.
    pub fn show_failure<T>(&self, mark: impl Fn(&mut Book) -> T) -> T {
        self.write(|book, _| Ok(mark(book))).unwrap_or_else(|_| {
            let _db = self.database();
            mark(&mut self.book.write().unwrap_or_else(PoisonError::into_inner))
        })
    }

    /// The latest in-memory records, including any failure that couldn't be saved.
    pub fn read(&self) -> RwLockReadGuard<'_, Book> {
        self.book.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serializes database access so closing waits for any transaction in progress.
    fn database(&self) -> MutexGuard<'_, Option<Database>> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queries file backups on demand. Leaves the database untouched after shutdown.
    pub fn with_connection<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReviewError>,
    ) -> Result<T, ReviewError> {
        let db = self.database();
        read(&db.as_ref().ok_or(ReviewError::Unknown)?.connection)
    }

    /// Releases the SQLite connection and exclusive lock after all worker threads exit. Windows can
    /// still read the last state in memory.
    pub fn close(&self) {
        self.database().take();
    }

    /// Commits the changes table and suggestion revision together. A single verification, backup,
    /// or undo increments the revision only once, even when it writes several rows.
    pub fn write_changes<T>(
        &self,
        id: &str,
        change: impl FnOnce(&mut Book, &Transaction) -> Result<T, ReviewError>,
    ) -> Result<T, ReviewError> {
        self.write(|book, tx| {
            let before = tx.total_changes();
            let result = change(book, tx)?;
            if tx.total_changes() != before
                && let Some(entry) = book.entries.get_mut(id)
            {
                let s = &mut Arc::make_mut(entry).suggestion;
                s.revision = s.revision.saturating_add(1);
            }
            Ok(result)
        })
    }

    /// Validates the operation against the same set of records and saves only changed items at
    /// commit.
    pub fn write<T>(
        &self,
        change: impl FnOnce(&mut Book, &Transaction) -> Result<T, ReviewError>,
    ) -> Result<T, ReviewError> {
        let mut db = self.database();
        let tx = db
            .as_mut()
            .ok_or(ReviewError::Unknown)?
            .connection
            .transaction()?;
        let old = self.read();
        let mut next = old.clone();
        let result = change(&mut next, &tx)?;
        save(&tx, "reviews", &old.runs, &next.runs)?;
        save(&tx, "suggestions", &old.entries, &next.entries)?;
        for (place, time) in &next.schedules {
            if old.schedules.get(place) != Some(time) {
                tx.execute(
                    "INSERT OR REPLACE INTO schedules VALUES (?1,?2,?3,?4,?5)",
                    params![
                        serde_json::to_string(place)?,
                        serde_json::to_string(&time.schedule)?,
                        time.last,
                        time.client,
                        time.through
                    ],
                )?;
            }
        }
        for place in old
            .schedules
            .keys()
            .filter(|p| !next.schedules.contains_key(*p))
        {
            tx.execute(
                "DELETE FROM schedules WHERE place=?1",
                [serde_json::to_string(place)?],
            )?;
        }
        tx.commit()?;
        drop(old);
        *self.book.write().unwrap_or_else(PoisonError::into_inner) = next;
        Ok(result)
    }
}

/// Parses all run records, suggestions, and schedules before committing an upgrade. Any read
/// failure rolls back the entire upgrade.
fn load_book(db: &Connection) -> Result<Book, ReviewError> {
    let mut book = Book {
        entries: load(db, "suggestions")?,
        runs: load(db, "reviews")?,
        ..Book::default()
    };
    for history in book.runs.values_mut() {
        let history = Arc::make_mut(history);
        history.run.window = history.window;
    }
    let mut query = db.prepare("SELECT place, schedule, last, client, through FROM schedules")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let place = serde_json::from_str(&row.get::<_, String>(0)?)?;
        let schedule = serde_json::from_str(&row.get::<_, String>(1)?)?;
        book.schedules.insert(
            place,
            Timing {
                schedule,
                last: row.get(2)?,
                client: row.get(3)?,
                through: row.get(4)?,
            },
        );
    }
    Ok(book)
}

/// Only the storage module supplies table names.
fn load<T: DeserializeOwned>(
    db: &Connection,
    table: &str,
) -> Result<BTreeMap<String, Arc<T>>, ReviewError> {
    let mut query = db.prepare(&format!("SELECT id,record FROM {table}"))?;
    let mut rows = query.query([])?;
    let mut values = BTreeMap::new();
    while let Some(row) = rows.next()? {
        values.insert(
            row.get(0)?,
            Arc::new(serde_json::from_str(&row.get::<_, String>(1)?)?),
        );
    }
    Ok(values)
}

/// Preserves the file backups associated with the suggestion ID when updating an existing record.
fn save<T: Serialize>(
    tx: &Transaction,
    table: &str,
    old: &BTreeMap<String, Arc<T>>,
    next: &BTreeMap<String, Arc<T>>,
) -> Result<(), ReviewError> {
    for (id, item) in next {
        if !old.get(id).is_some_and(|before| Arc::ptr_eq(before, item)) {
            tx.execute(&format!("INSERT INTO {table} VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET record=excluded.record"), params![id, serde_json::to_string(&**item)?])?;
        }
    }
    for id in old.keys().filter(|id| !next.contains_key(*id)) {
        tx.execute(&format!("DELETE FROM {table} WHERE id=?1"), [id])?;
    }
    Ok(())
}

impl From<std::io::Error> for ReviewError {
    /// Returns only the operating system's explanation for file system errors.
    fn from(error: std::io::Error) -> Self {
        Self::Store(error.to_string())
    }
}

impl From<rusqlite::Error> for ReviewError {
    /// The database may contain damaged data, so error messages exclude raw query results.
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error() {
            Some(info)
                if matches!(
                    info.code,
                    rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt
                ) =>
            {
                Self::DatabaseDamaged
            }
            Some(info) => Self::Store(info.to_string()),
            None => Self::DatabaseDamaged,
        }
    }
}

impl From<serde_json::Error> for ReviewError {
    /// Keeps the actual values of damaged fields out of the interface.
    fn from(_: serde_json::Error) -> Self {
        Self::DatabaseDamaged
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store.rs"]
mod tests;

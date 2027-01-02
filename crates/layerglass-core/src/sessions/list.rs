//! Lists sessions using log openings, recent records, and database summaries. Full counts become
//! available after a complete read.

use super::database::{Database, Opened};
use super::open::Source;
use super::{SessionCloner, SessionError};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::{Candidate, Confirmation, Place, Session, SessionFormat};
use crate::Roots;
use crate::fs::paths;
use crate::model::SessionSummary;
use crate::model::ids;
use crate::sources::text;

/// Maximum bytes to read from a log to find the first message. A session can start with lengthy
/// system instructions.
const START: u64 = 8 * 1024 * 1024;

/// The results of one search. IDs are valid only in this list. The interface uses them to open
/// sessions so paths stay in the core.
pub struct SessionList {
    format: &'static dyn SessionFormat,
    roots: Roots,
    place: Place,
    entries: Vec<Entry>,
    cloner: Arc<dyn SessionCloner>,
}

/// A session in the list, including a subagent session.
struct Entry {
    id: String,
    found: Arc<Candidate>,
    database: Option<&'static dyn Database>,
    child: Mutex<Option<Box<Child>>>,
}

/// Caches the position and counts of file-backed subagents for incremental refreshes. Releases
/// database-backed sessions after a complete read.
struct Child {
    session: Session,
    summary: Option<SessionSummary>,
}

/// The tool, configuration directory, and cloning capability specified by the registry.
pub(crate) struct Library<'a> {
    pub format: &'static dyn SessionFormat,
    pub tool: &'a str,
    pub place: Place,
    pub roots: &'a Roots,
    pub cloner: Arc<dyn SessionCloner>,
}

impl SessionList {
    /// Lists top-level sessions in `library.place`, optionally filtered by project. Skips
    /// Layerglass tasks and keeps descendants available by ID. IDs include the stable tool name.
    /// Stops scanning when `stopped` returns `true`.
    pub(crate) fn find(
        library: Library<'_>,
        project: Option<&str>,
        marker: &str,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(Self, Vec<SessionSummary>), SessionError> {
        let Library {
            format,
            tool,
            place,
            roots,
            cloner,
        } = library;
        let home = place.home.as_path();
        let folder = home.to_string_lossy();
        let mut seen = HashSet::new();
        let mut opened = HashMap::new();
        let mut entries = Vec::new();
        let mut add = |found: Candidate, database| {
            let id = ids::id('e', &[tool, &folder, &found.id]);
            if seen.insert(id.clone()) {
                entries.push(Entry {
                    id,
                    found: Arc::new(found),
                    database,
                    child: Mutex::default(),
                });
            }
        };
        let mut locations = format.find(home, roots);
        if let Some((path, catalog)) = locations.catalog
            && !stopped()
        {
            let db = Opened::new(&path, cloner.as_ref())?;
            let mut files = catalog(&db.conn, home)?;
            let confirm = confirm_catalog(path, db, catalog, home.to_owned(), Arc::clone(&cloner));
            for file in &mut files {
                file.confirm = Some(Arc::clone(&confirm));
            }
            locations.files.extend(files);
        }
        let mut files = HashSet::new();
        for file in locations.files {
            if stopped() {
                break;
            }
            if text::stamp(&file.path).is_some_and(|stamp| files.insert(stamp.identity())) {
                add(file, None);
            }
        }
        for (path, query) in locations.databases {
            if stopped() {
                break;
            }
            let db = Opened::new(&path, cloner.as_ref())?;
            for found in query.list(&db.conn, &path)? {
                add(found, Some(query));
            }
            opened.insert(path, db);
        }
        let mut list = Self {
            format,
            roots: roots.clone(),
            place,
            entries,
            cloner,
        };
        let mut kept = HashSet::new();
        let mut summaries = Vec::new();
        for entry in &list.entries {
            if stopped() {
                break;
            }
            let elsewhere = |folder: &Path| {
                project.is_some_and(|id| matching_project(folder, |key| key == id).is_none())
            };
            let found = &entry.found;
            if found.parent.is_some()
                || found
                    .folder
                    .as_deref()
                    .is_some_and(|f| elsewhere(Path::new(f)))
            {
                continue;
            }
            let mut session = list.session(entry);
            match session.read_start(START, opened.get(&found.path)) {
                Ok(()) => {}
                Err(SessionError::Read(_)) => continue,
                Err(error) => return Err(error),
            }
            if session.is_empty()
                || !found.matches(&session.index)
                || session
                    .first_words()
                    .is_some_and(|words| words.starts_with(marker))
                || session.folder().is_none_or(elsewhere)
            {
                continue;
            }
            kept.insert(found.id.clone());
            summaries.push(session.summary());
        }
        // Subagents can start their own subagents. Keep them all together.
        loop {
            let before = kept.len();
            for entry in &list.entries {
                if entry
                    .found
                    .parent
                    .as_ref()
                    .is_some_and(|p| kept.contains(p))
                {
                    kept.insert(entry.found.id.clone());
                }
            }
            if kept.len() == before {
                break;
            }
        }
        list.entries.retain(|entry| kept.contains(&entry.found.id));
        summaries.sort_by_key(|row: &SessionSummary| std::cmp::Reverse(row.last_active));
        Ok((list, summaries))
    }

    /// Opens a session. Returns `None` if the ID isn't in this list.
    pub fn open(&self, id: &str) -> Option<Session> {
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        Some(self.session(entry))
    }

    /// Reads subagents in order until the user leaves the session or revokes access.
    pub fn read_subagents(&self, id: &str, stopped: &dyn Fn() -> bool) -> Vec<SessionSummary> {
        let Some(parent) = self.entries.iter().find(|entry| entry.id == id) else {
            return Vec::new();
        };
        let mut out: Vec<_> = self
            .children(&parent.found.id)
            .take_while(|_| !stopped())
            .filter_map(|entry| {
                let mut saved = entry
                    .child
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                let child = saved.get_or_insert_with(|| {
                    Box::new(Child {
                        session: self.session(entry),
                        summary: None,
                    })
                });
                if let Some(summary) = &child.summary
                    && child.session.is_current()
                {
                    return Some(summary.clone());
                }
                child.summary = None;
                if child.session.read(stopped).is_err() {
                    *saved = None;
                    return None;
                }
                let summary = child.session.summary();
                if summary.counts.is_none() || stopped() {
                    return None;
                }
                if entry.database.is_some() {
                    *saved = None;
                } else {
                    child.summary = Some(summary.clone());
                }
                Some(summary)
            })
            .collect();
        out.sort_by_key(|row| row.started);
        out
    }

    /// Returns sessions started directly by the session whose tool-assigned ID is `parent`.
    fn children<'a>(&'a self, parent: &'a str) -> impl Iterator<Item = &'a Entry> {
        self.entries
            .iter()
            .filter(move |entry| entry.found.parent.as_deref() == Some(parent))
    }

    /// A registered session that hasn't been read yet.
    fn session(&self, entry: &Entry) -> Session {
        let children: HashMap<_, _> = self
            .children(&entry.found.id)
            .map(|child| {
                (
                    child
                        .found
                        .reference
                        .as_ref()
                        .unwrap_or(&child.found.id)
                        .clone(),
                    child.id.clone(),
                )
            })
            .collect();
        Session::new(
            entry.id.clone(),
            self.format,
            &self.roots,
            &self.place,
            Arc::clone(&entry.found),
            children,
            entry.database.map_or(Source::New, |query| {
                Source::rows(query, Arc::clone(&self.cloner))
            }),
        )
    }
}

/// Clones the summary database for another check only when it changes. All sessions share the IDs
/// and directories from this query.
fn confirm_catalog(
    path: PathBuf,
    db: Opened,
    catalog: super::Catalog,
    home: PathBuf,
    cloner: Arc<dyn SessionCloner>,
) -> Confirmation {
    let known = Mutex::new((db.version, None));
    Arc::new(move |found| {
        let mut state = known.lock().unwrap_or_else(|error| error.into_inner());
        if !state.0.current(&path) {
            if paths::missing(&path) {
                return Err(SessionError::SessionGone);
            }
            let db = Opened::new(&path, cloner.as_ref())?;
            let folders = catalog(&db.conn, &home)?
                .into_iter()
                .map(|candidate| (candidate.id, candidate.folder))
                .collect::<HashMap<_, _>>();
            *state = (db.version, Some(folders));
        }
        if let Some(folders) = &state.1
            && folders.get(&found.id) != Some(&found.folder)
        {
            return Err(SessionError::SessionGone);
        }
        Ok(())
    })
}

/// Tries the directory recorded by the tool first. Resolves symbolic links to the actual location
/// only if that directory doesn't match.
fn matching_project(folder: &Path, matches: impl Fn(&str) -> bool) -> Option<String> {
    let id = ids::project_id(folder);
    if matches(&id) {
        return Some(id);
    }
    let real = paths::real_dir(folder)?;
    let id = ids::project_id(&real);
    matches(&id).then_some(id)
}

impl Session {
    /// Reviews and the session list use the same rules to match project IDs. Resolving symbolic
    /// links requires the current mount table.
    pub fn matching_project(&self, matches: impl Fn(&str) -> bool) -> Option<String> {
        matching_project(self.folder()?, matches)
    }
}

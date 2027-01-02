//! Tracks this Mac's configuration sources, the app data location, and the readings in use by
//! windows. Windows in the same process share one instance. New windows use it to find windows with
//! the same read options and reuse their scans and file watchers.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use layerglass_core::{Preferences, ReadScope, Roots};

use crate::reading::{Choice, Reading};
use crate::window::Window;
use crate::{LayerglassError, MountedVolumes, folders};

/// A weak reference to the shared instance. Improve can keep it alive after all windows close.
static CURRENT: Mutex<Weak<Machine>> = Mutex::new(Weak::new());

/// The sources and list of readings shared by all windows.
pub(crate) struct Machine {
    /// Reads the system mount table afresh for each operation. Tests supply an in-memory
    /// implementation.
    pub(crate) volumes: Arc<dyn MountedVolumes>,
    /// The source of Codex system preferences. The app uses the system reader. Tests use an empty
    /// or in-memory implementation.
    pub(crate) system_preferences: Arc<dyn Preferences>,
    /// The locations to read. The app uses the home folder and `/`. Tests use temporary
    /// directories.
    pub(crate) roots: Roots,
    /// The app data folder that stores the list of manually added folders and preferences.
    pub(crate) data_folder: PathBuf,
    /// The readings in use by windows. Windows own them. This list serves only for lookup.
    readings: Mutex<Vec<Weak<Reading>>>,
}

/// The locked list of readings. The lock covers windows joining, leaving, or switching read options
/// so other windows see only the state before or after a change.
pub(crate) struct Readings<'a>(MutexGuard<'a, Vec<Weak<Reading>>>);

impl Machine {
    /// Creates an independent instance with the given sources.
    pub(crate) fn new(
        roots: Roots,
        data_folder: PathBuf,
        volumes: Arc<dyn MountedVolumes>,
        system_preferences: Arc<dyn Preferences>,
    ) -> Arc<Self> {
        Arc::new(Self {
            volumes,
            system_preferences,
            roots,
            data_folder,
            readings: Mutex::default(),
        })
    }

    /// Returns the app's current instance. The first window builds it with `create` and later
    /// windows reuse it.
    pub(crate) fn current(
        create: impl FnOnce() -> Result<Arc<Self>, LayerglassError>,
    ) -> Result<Arc<Self>, LayerglassError> {
        let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(machine) = current.upgrade() {
            return Ok(machine);
        }
        let machine = create()?;
        *current = Arc::downgrade(&machine);
        Ok(machine)
    }

    /// Starts a read by fetching the mount table once for all scans and path checks within it.
    /// Dropping the guard clears the read environment.
    pub(crate) fn read_scope(&self) -> ReadScope {
        ReadScope::start_with(|| self.volumes.volumes())
    }

    /// Returns the locations to read now, including manually added folders.
    pub(crate) fn roots_now(&self) -> Roots {
        let mut roots = self.roots.clone();
        roots.added = folders::load(&self.data_folder);
        roots
    }

    /// Locks the list of readings.
    pub(crate) fn readings(&self) -> Readings<'_> {
        Readings(self.readings.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Readings<'_> {
    /// Adds `window` to a reading matching `choice` other than `own` and returns that reading. When
    /// `ready` is true, considers only readings with results available immediately. Excludes
    /// readings with no windows because they no longer receive updates.
    pub(crate) fn join(
        &self,
        window: &Arc<Window>,
        choice: &Choice,
        own: &Arc<Reading>,
        ready: bool,
    ) -> Option<Arc<Reading>> {
        self.0.iter().filter_map(Weak::upgrade).find(|other| {
            !Arc::ptr_eq(other, own) && (!ready || other.is_ready()) && other.admit(window, choice)
        })
    }

    /// Creates and registers a reading for `window` and removes entries for readings already
    /// released.
    pub(crate) fn open(
        &mut self,
        machine: &Arc<Machine>,
        choice: Choice,
        window: &Arc<Window>,
    ) -> Arc<Reading> {
        let reading = Reading::new(Arc::clone(machine), choice, window);
        self.0.retain(|entry| entry.strong_count() > 0);
        self.0.push(Arc::downgrade(&reading));
        reading
    }
}

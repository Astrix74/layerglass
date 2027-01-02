//! The macOS app calls these APIs through UniFFI. [Core](Core) handles refreshes, file watching,
//! and preferences. A [snapshot](Snapshot) provides configuration, search, and session lists by ID.
//! [OpenSession] holds an open session. Failures to read configuration or sessions return
//! [LayerglassError].
//!
//! [Improve] manages reviews, suggestions, and changes. Failed operations return [ImproveError].
//! The [security model](../../../docs/security-model.md) describes the data the app saves.

// Here UniFFI generates the code Swift needs to call this crate. The core exposes its types through
// its own scaffolding.
uniffi::setup_scaffolding!();

/// The catalog of kind names and descriptions, documentation pages, tool names, key and field
/// descriptions, groups, and hook event order.
mod catalog;
/// Reads and writes Layerglass's own files in the app data folder.
mod data_file;
/// Checks only whether a link points to official documentation.
mod docs;
/// Tells Swift why an operation failed.
mod error;
/// Opens files by ID, searches their contents, and reveals secrets.
mod files;
/// Checks, registers, and removes folders the user adds manually.
mod folders;
/// Reviews, suggestions, edits, and undo in Improve.
mod improve;
/// The sources on this Mac and the readings currently in use by windows.
mod machine;
/// The complete mount table the operating system supplies to the core.
mod mounted_volumes;
/// Layerglass preferences for the last setup viewed for each tool and the window appearance.
mod preferences;
/// Temporary projects selected in the system picker and access granted for the current session.
mod project_preview;
/// A scan, its file watcher, and the windows that share the same read options.
mod reading;
/// Results from the rules layer, including project lists, project pages, usage references, and
/// search results.
mod rules;
/// Holds name rankings and a cancellation token only for the duration of one search.
mod search;
pub use project_preview::{PreviewSession, ProjectPreview};
pub use search::{PendingSearch, SearchPage};
/// Handles how windows get reports, switch clients, and select a reading.
mod scan;
/// Lists, opens, and incrementally reads sessions for the sessions page.
mod sessions;
/// Pins a scan so the report and queries by ID always use the same reading.
mod snapshot;
/// The fixed preference domains and keys the core defines for the native UI to watch.
mod system_preferences;
/// Watches files already read, rereads them on change, and notifies Swift if the report changes.
mod watch;
/// A window's own authorization, displayed report, and notification handler.
mod window;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use layerglass_core::Roots;
use layerglass_core::model::ToolId;

use machine::Machine;
use reading::{Choice, Reading};
use window::Window;

pub use catalog::{
    all_files_docs, field_sentence, hook_events, item_docs, keybinding_action, keybinding_context,
    kind_info, setting_sentence, setting_topics, supported_tools, tool_name,
};
pub use docs::is_docs_link;
pub use error::LayerglassError;
pub use files::{FileSearch, ResourceFile};
pub use folders::AddedFolder;
pub use folders::registered_paths;
pub use improve::{Improve, ImproveError, ImproveListener, agent_login, runs_reviews};
pub use mounted_volumes::MountedVolumes;
pub use preferences::{
    Appearance, Preferences, read_app_preferences, read_preferences, save_app_preferences,
    save_preferences,
};
pub use rules::{ProjectView, SetupView, read_query};
pub use scan::{ReportUpdate, ScanProgress};
pub use sessions::{FoundSessions, OpenSession, SessionReading, SessionUpdate, reads_sessions};
pub use snapshot::Snapshot;
pub use system_preferences::system_preference_keys;
pub use watch::{ChangeListener, WatchStart};

/// An environment variable set only by tests. It redirects the system root, including
/// `/Library/Application Support`, `/etc`, and Homebrew, to a test directory so tests don't read
/// this Mac's system directories. The home folder still comes from `HOME`. Normally the variable is
/// unset and the system root is `/`.
#[cfg(debug_assertions)]
const TEST_SYSTEM_ROOT: &str = "LAYERGLASS_TEST_SYSTEM_ROOT";

/// Layerglass's app identifier (AGENTS.md), also used as the name of its data folder.
const APP_ID: &str = "io.github.astrix74.layerglass";

/// The folder under the home folder where macOS stores app data.
const APP_SUPPORT: &str = "Library/Application Support";

/// Swift holds one core per window. Each operation is a method that multiple threads can call
/// concurrently. Windows with the same read options share a [`Reading`] that handles scans and file
/// watching. Each delivered scan goes into a `Snapshot` that answers queries by ID.
#[derive(uniffi::Object)]
pub struct Core {
    /// The sources to read and the readings other windows in this app are using.
    machine: Arc<Machine>,
    /// This window's own authorization, displayed report, and notification handler.
    window: Arc<Window>,
    /// The reading this window uses. Switching clients or viewing a temporary project may select a
    /// different one.
    reading: Mutex<Arc<Reading>>,
    /// Serializes changes to this window's read options, manually added folders, and saved
    /// preferences so concurrent updates can't overwrite each other.
    operation: Mutex<()>,
}

#[uniffi::export]
impl Core {
    /// Creates a core for the current user on this Mac. Reads from the home folder and `/` and
    /// stores app data in `~/Library/Application Support/io.github.astrix74.layerglass`. `volumes`
    /// supplies the complete mount table. Fails if the home folder can't be found. Swift calls `try
    /// Core(volumes: mountedVolumesForApp(), clients: [:])`.
    #[uniffi::constructor]
    /// Windows share a mount table reader and can reuse scans when their read options match.
    /// `clients` holds the client IDs last selected in this window.
    /// IDs carry no paths or authorization. Each scan matches them only against clients it finds
    /// and drops IDs for clients that are gone.
    pub fn new(
        volumes: Arc<dyn MountedVolumes>,
        clients: HashMap<ToolId, String>,
    ) -> Result<Arc<Self>, LayerglassError> {
        let machine = Machine::current(|| Self::real_machine(volumes))?;
        Ok(Arc::new(Self::open(machine, clients)))
    }
}

impl Core {
    /// Gets the current user's home folder, system root, and app data folder.
    fn real_machine(volumes: Arc<dyn MountedVolumes>) -> Result<Arc<Machine>, LayerglassError> {
        #[cfg(debug_assertions)]
        let testing = std::env::var_os(TEST_SYSTEM_ROOT);
        #[cfg(not(debug_assertions))]
        let testing: Option<std::ffi::OsString> = None;
        let roots = if let Some(system) = &testing {
            Roots {
                home: std::env::home_dir().ok_or(LayerglassError::NoHome)?,
                user_name: None,
                system: PathBuf::from(system),
                added: Vec::new(),
            }
        } else {
            Roots::current().ok_or(LayerglassError::NoHome)?
        };
        let preferences: Arc<dyn layerglass_core::Preferences> = if testing.is_some() {
            Arc::new(layerglass_core::NoPreferences)
        } else {
            Arc::new(layerglass_core::SystemPreferences)
        };
        let data_folder = roots.home.join(APP_SUPPORT).join(APP_ID);
        Ok(Machine::new(roots, data_folder, volumes, preferences))
    }

    /// Opens a window on `machine` before reading anything. Chooses the read options up front so
    /// other windows can't join using the defaults.
    fn open(machine: Arc<Machine>, clients: HashMap<ToolId, String>) -> Self {
        let window = Arc::new(Window::default());
        let choice = Choice {
            clients,
            preview: None,
        };
        let reading = machine.readings().open(&machine, choice, &window);
        Self {
            machine,
            window,
            reading: Mutex::new(reading),
            operation: Mutex::default(),
        }
    }

    /// Opens another window in the same app. Tests use this to check sharing across windows. The
    /// app uses `new`.
    pub fn another_window(&self, clients: HashMap<ToolId, String>) -> Self {
        Self::open(Arc::clone(&self.machine), clients)
    }

    /// Waits for this operation's turn.
    pub(crate) fn operation(&self) -> MutexGuard<'_, ()> {
        self.operation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Creates a core that reads from `roots` and writes its own files in `data_folder`. Tests use
    /// it with temporary directories. Swift can't access it.
    pub fn with_roots(
        roots: Roots,
        data_folder: PathBuf,
        volumes: Arc<dyn MountedVolumes>,
    ) -> Self {
        Self::with_preferences(
            roots,
            data_folder,
            volumes,
            Arc::new(layerglass_core::NoPreferences),
        )
    }

    /// Creates a core with explicit configuration sources. Tests supply an in-memory preferences
    /// reader. The app uses `new` to select the system reader.
    pub fn with_preferences(
        roots: Roots,
        data_folder: PathBuf,
        volumes: Arc<dyn MountedVolumes>,
        preferences: Arc<dyn layerglass_core::Preferences>,
    ) -> Self {
        Self::open(
            Machine::new(roots, data_folder, volumes, preferences),
            HashMap::new(),
        )
    }
}

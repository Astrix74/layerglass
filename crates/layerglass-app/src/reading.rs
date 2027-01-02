//! Scans this Mac with a given set of options, retains the latest scan, and watches the files it
//! read. Windows with the same options share a reading. A file change triggers one reread followed
//! by a notification to each window. [`Core`](crate::Core) decides how windows join and leave. File
//! watching lives in `watch.rs`.
//!
//! Locks are acquired in the following order. No earlier lock can be acquired while a later one is
//! held. The order is `Core::operation`, `Reading::turn`, `Machine::readings`, `Window::handed`,
//! `Core::reading`, `Reading::watching`, `Reading::last`, and finally `Reading::choice` and
//! `Reading::windows`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use layerglass_core::model::{ToolHeading, ToolId};
use layerglass_core::{PreviewDirectory, Roots, Scan};

use crate::LayerglassError;
use crate::machine::Machine;
use crate::watch::Watching;
use crate::window::Window;

/// The read options for this Mac, including the client for each tool and any temporary project
/// being viewed.
#[derive(Clone, Default)]
pub(crate) struct Choice {
    /// Explicitly selected client IDs. Tools without an entry use the first client in the list.
    pub(crate) clients: HashMap<ToolId, String>,
    /// The temporary project supplied by the system picker. Never written to disk.
    pub(crate) preview: Option<PreviewDirectory>,
}

/// The latest scan, file watcher, and windows using a given set of read options.
pub(crate) struct Reading {
    pub(crate) machine: Arc<Machine>,
    /// The read options. They can change in place when only one window uses this reading.
    choice: Mutex<Choice>,
    /// The latest scan, or `None` before the first read. An `Arc` lets ongoing queries keep using
    /// the old scan while a new one takes its place.
    last: Mutex<Option<Arc<Scan>>>,
    /// Serializes reads so the last one to finish is always the latest.
    turn: Mutex<()>,
    /// The windows using this reading. References expire automatically when their windows are
    /// released.
    windows: Mutex<Vec<Weak<Window>>>,
    /// The file watcher, or `None` until a window calls `watch`.
    pub(crate) watching: Mutex<Option<Watching>>,
}

/// Checks whether the tool actually uses client `id`. The current scan must have found the client
/// and listed it first for this tool.
pub(crate) fn selected(scan: &Scan, tool: ToolId, id: &str) -> bool {
    tool.descriptor().is_some_and(|item| {
        scan.installations().iter().any(|entry| {
            entry.name == item.name && entry.clients.first().is_some_and(|client| client.id == id)
        })
    })
}

/// Checks whether switching from `old` to `new` invalidates previous snapshots. Switching clients
/// or removing a manually added folder revokes read access through old file IDs.
pub(crate) fn revokes(old: &Scan, new: &Scan) -> bool {
    let active = |scan: &Scan| {
        scan.installations()
            .iter()
            .map(|entry| entry.clients.first().map(|client| client.id.clone()))
            .collect::<Vec<_>>()
    };
    let folders = &new.report().registered_folders;
    active(old) != active(new)
        || old
            .report()
            .registered_folders
            .iter()
            .any(|before| !folders.iter().any(|now| now.id == before.id))
}

impl Reading {
    /// Creates a reading for `window` with the options in `choice`. No scan has run yet.
    pub(crate) fn new(machine: Arc<Machine>, choice: Choice, window: &Arc<Window>) -> Arc<Self> {
        Arc::new(Self {
            machine,
            choice: Mutex::new(choice),
            last: Mutex::default(),
            turn: Mutex::default(),
            windows: Mutex::new(vec![Arc::downgrade(window)]),
            watching: Mutex::default(),
        })
    }

    /// Waits for the caller's turn to read.
    pub(crate) fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Locks the read options.
    pub(crate) fn choice(&self) -> MutexGuard<'_, Choice> {
        self.choice.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Locks the latest scan.
    fn last(&self) -> MutexGuard<'_, Option<Arc<Scan>>> {
        // Reuse the lock even if a thread panicked. It always holds a complete scan, never a
        // partial update.
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns a shared reference to the latest scan, or `None` before the first read. Replacing
    /// the scan later leaves this reference intact.
    pub(crate) fn latest(&self) -> Option<Arc<Scan>> {
        self.last().clone()
    }

    /// Gets the latest scan and the current access ID for `window` under one lock. This prevents
    /// access revoked during a scan replacement from being paired with a new ID.
    pub(crate) fn latest_for(&self, window: &Window) -> Option<(Arc<Scan>, u64)> {
        let last = self.last();
        let scan = last.clone()?;
        Some((scan, window.access.load(Ordering::Acquire)))
    }

    /// Returns active windows still using this reading.
    pub(crate) fn windows(&self) -> Vec<Arc<Window>> {
        self.windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|window| !window.is_retired())
            .collect()
    }

    /// Checks whether any windows still use this reading. Once none remain, reads stop and no new
    /// windows can join.
    pub(crate) fn is_wanted(&self) -> bool {
        !self.windows().is_empty()
    }

    /// Stops the read if no windows still use this reading.
    fn ensure_wanted(&self) -> Result<(), LayerglassError> {
        if self.is_wanted() {
            Ok(())
        } else {
            Err(LayerglassError::NotScanned)
        }
    }

    /// Checks whether `window` is the only window using this reading.
    pub(crate) fn is_used_only_by(&self, window: &Arc<Window>) -> bool {
        self.windows()
            .iter()
            .all(|other| Arc::ptr_eq(other, window))
    }

    /// Returns whether `window` joined this reading with the requested `choice`. Requires at least
    /// one existing window and matching options. Access to a temporary project belongs to one
    /// window, so readings with a temporary project can't be shared. Closing a preview revokes
    /// access before replacing the scan, so the latest scan must also be free of temporary
    /// projects.
    ///
    /// Deactivating a window also takes the options lock. No window can leave between the check and
    /// admission, so the watcher won't stop because the window count briefly fell to zero.
    pub(crate) fn admit(&self, window: &Arc<Window>, choice: &Choice) -> bool {
        let last = self.last();
        let own = self.choice();
        let fits = own.preview.is_none()
            && choice.preview.is_none()
            && own.clients == choice.clients
            && last.as_ref().is_none_or(|scan| !scan.has_preview())
            && self.is_wanted();
        if fits {
            self.windows
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Arc::downgrade(window));
        }
        fits
    }

    /// Removes a window. When the last window leaves, returns the file watcher for the caller to
    /// drop after releasing all locks. Dropping it waits for the system watcher thread to exit.
    #[must_use = "drop the watcher after releasing all locks"]
    pub(crate) fn remove_window(&self, window: &Arc<Window>) -> Option<Watching> {
        self.windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|other| {
                other
                    .upgrade()
                    .is_some_and(|other| !Arc::ptr_eq(&other, window))
            });
        if self.is_wanted() {
            return None;
        }
        self.watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Returns the current access grant for the temporary project. Discards it if the directory has
    /// been replaced or moved away. The caller has already started a read.
    pub(crate) fn current_preview(&self) -> Option<PreviewDirectory> {
        let mut choice = self.choice();
        if choice.preview.as_ref().is_some_and(|dir| !dir.is_current()) {
            choice.preview = None;
        }
        choice.preview.clone()
    }

    /// Returns the read options currently in effect. The caller has already started a read.
    pub(crate) fn current_choice(&self) -> Choice {
        let preview = self.current_preview();
        Choice {
            clients: self.choice().clients.clone(),
            preview,
        }
    }

    /// Switches to `choice` in place and revokes access to any temporary project it replaces. Only
    /// `window` uses this reading. Skips the switch if the window is inactive. The caller keeps the
    /// list of readings locked until it installs a scan with the new options.
    pub(crate) fn change(&self, window: &Window, choice: Choice) -> Result<(), LayerglassError> {
        let mut current = self.choice();
        window.ensure_active()?;
        let old = std::mem::replace(&mut *current, choice);
        if let Some(old) = old.preview
            && current
                .preview
                .as_ref()
                .is_none_or(|new| new.generation() != old.generation())
        {
            old.revoke();
        }
        Ok(())
    }

    /// Handles a window's first report request. Reuses an available scan unless file watching
    /// failed. Otherwise runs a scan.
    pub(crate) fn read_or_reuse(
        &self,
        discovered: impl FnOnce(Vec<ToolHeading>),
    ) -> Result<(), LayerglassError> {
        // Show existing results without waiting for a background reread. Any changes trigger the
        // usual notification when it finishes.
        if self.is_ready() {
            return self.ensure_wanted();
        }
        // If another window is running the first scan, wait for it instead of scanning again.
        let turn = self.turn();
        if self.is_ready() {
            return self.ensure_wanted();
        }
        self.read_in_turn(&turn, None, discovered).map(|_| ())
    }

    /// A new window can use a scan before watching starts or while watching is available.
    pub(crate) fn is_ready(&self) -> bool {
        self.latest().is_some() && self.is_followed()
    }

    /// Rereads the configuration. If the watcher reports a single changed file, `changed`
    /// identifies it. Recomputes only that file when a partial read is possible.
    pub(crate) fn read(
        &self,
        changed: Option<&Path>,
        discovered: impl FnOnce(Vec<ToolHeading>),
    ) -> Result<Arc<Scan>, LayerglassError> {
        self.read_in_turn(&self.turn(), changed, discovered)
    }

    /// Reads and publishes once after acquiring the turn. The entire read shares a mount table,
    /// folder registrations, and disk cache.
    fn read_in_turn(
        &self,
        _turn: &MutexGuard<'_, ()>,
        changed: Option<&Path>,
        discovered: impl FnOnce(Vec<ToolHeading>),
    ) -> Result<Arc<Scan>, LayerglassError> {
        // Windows may have left while we waited. Check before fetching the mount table or reading
        // any files.
        self.ensure_wanted()?;
        let _scope = self.machine.read_scope();
        self.ensure_wanted()?;
        let roots = self.machine.roots_now();
        let mut choice = self.current_choice();
        // Run a full scan for temporary projects, structural changes, or unclear dependencies.
        let previous = self.latest();
        if let Some(path) = changed
            && choice.preview.is_none()
            && let Some(previous) = previous
            && let Some(next) = previous.refresh_file(&roots, path)
        {
            let scan = Arc::new(next);
            self.store(&scan)?;
            return Ok(scan);
        }
        let mut scan = self.scan(&roots, &choice, discovered)?;
        if choice
            .preview
            .as_ref()
            .is_some_and(|dir| !scan.can_present_preview(dir))
        {
            // The scan could not confirm the preview and its navigation row. Rescan without it so a
            // replacement directory cannot inherit the original grant.
            self.choice().preview = None;
            choice.preview = None;
            scan = self.scan(&roots, &choice, |_| {})?;
        }
        self.publish(&scan)?;
        Ok(scan)
    }

    /// Scans with the options in `choice` without publishing the result. The caller holds the turn
    /// and has already started a read.
    pub(crate) fn scan(
        &self,
        roots: &Roots,
        choice: &Choice,
        discovered: impl FnOnce(Vec<ToolHeading>),
    ) -> Result<Arc<Scan>, LayerglassError> {
        self.ensure_wanted()?;
        let scan = Arc::new(layerglass_core::scan_with_project_databases(
            roots,
            Arc::clone(&self.machine.system_preferences),
            choice.preview.as_ref(),
            &choice.clients,
            Some(&crate::sessions::Copies(self.machine.data_folder.clone())),
            |tools| {
                if self.is_wanted() {
                    discovered(tools);
                }
            },
        ));
        self.ensure_wanted()?;
        Ok(scan)
    }

    /// Installs the new scan and updates the watcher to cover what the scan read.
    pub(crate) fn publish(&self, scan: &Arc<Scan>) -> Result<(), LayerglassError> {
        self.store(scan)?;
        self.follow(scan);
        self.ensure_wanted()
    }

    /// Installs the new scan. If old snapshots are no longer usable, invalidates them for every
    /// window under the same lock.
    pub(crate) fn store(&self, scan: &Arc<Scan>) -> Result<(), LayerglassError> {
        let mut last = self.last();
        self.ensure_wanted()?;
        // Drop missing clients so the selection won't take effect again if a client is reinstalled
        // at the same path.
        self.choice()
            .clients
            .retain(|tool, id| selected(scan, *tool, id));
        if last.as_ref().is_some_and(|old| revokes(old, scan)) {
            for window in self.windows() {
                window.revoke_snapshots();
            }
        }
        *last = Some(Arc::clone(scan));
        Ok(())
    }

    /// Notifies each window that the report changed, skipping `except`, the window that will fetch
    /// the report itself.
    pub(crate) fn tell_windows(&self, except: Option<&Arc<Window>>) {
        let Some(scan) = self.latest() else {
            return;
        };
        for window in self.windows() {
            if except.is_none_or(|own| !Arc::ptr_eq(own, &window)) {
                window.tell_if_changed(&scan);
            }
        }
    }
}

//! Handles report requests from windows. The UI first calls `scan_reporting`. After a file changes
//! and the API rereads it and notifies the UI, the UI calls `update` for the new report and visible
//! changes, including what to flash and which files to mention at the bottom. The returned snapshot
//! handles opening files, finding text, and revealing secrets using file IDs from the same report.
//! Scanning lives in `reading.rs`. This module selects the reading for each window.

use std::sync::{Arc, PoisonError};

use layerglass_core::Scan;
use layerglass_core::model::{ReportChange, ShownSetup, ToolHeading, ToolId};
use layerglass_core::rules::report_change;

use crate::reading::{Choice, Reading, revokes, selected};
use crate::window::PublishedConfiguration;
use crate::{Core, LayerglassError, Snapshot};

/// Reports progress during the first scan. Only installation status and versions can be delivered
/// early while project configuration is still loading.
#[uniffi::export(with_foreign)]
pub trait ScanProgress: Send + Sync {
    /// Reports verified tools from the scan thread. The window updates on the main thread.
    fn found_tools(&self, tools: Vec<ToolHeading>);
}

/// What the UI needs after a file changes. Includes the new snapshot and the differences from
/// what's currently on screen.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ReportUpdate {
    /// The snapshot of the latest scan. Both the report and subsequent queries use it.
    pub snapshot: Arc<Snapshot>,
    /// Visible changes include items and files to flash and files to mention at the bottom. Both
    /// lists are empty if nothing changed.
    pub change: ReportChange,
}

#[uniffi::export]
impl Core {
    /// Reads each tool's configuration, retains the scan, and returns the latest snapshot. Creates
    /// temporary database copies only in the app directory. Swift calls this off the main thread
    /// because a scan takes several hundred milliseconds.
    pub fn scan(&self) -> Result<Arc<Snapshot>, LayerglassError> {
        let _turn = self.operation();
        self.read_again()?;
        self.hand_latest()
    }

    /// Switches clients, rechecks that the selected client is still present, and invalidates old
    /// snapshots.
    pub fn select_client(
        &self,
        tool: ToolId,
        id: String,
    ) -> Result<Arc<Snapshot>, LayerglassError> {
        let _operation = self.operation();
        let reading = self.reading();
        let _turn = reading.turn();
        let Some(item) = tool.descriptor() else {
            return Err(LayerglassError::NotScanned);
        };
        if !self
            .last()?
            .installations()
            .iter()
            .any(|h| h.name == item.name && h.clients.iter().any(|c| c.id == id))
        {
            return Err(LayerglassError::NotScanned);
        }
        let _scope = self.machine.read_scope();
        let mut choice = reading.current_choice();
        choice.clients.insert(tool, id.clone());
        if self.join(&reading, &choice)? {
            // The other reading may have just refreshed after we joined and found the target gone.
            return self.hand_if(|scan| selected(scan, tool, &id));
        }
        let next = reading.scan(&self.machine.roots_now(), &choice, |_| {})?;
        // The target may disappear after the picker opens. Don't count the scan's default fallback
        // as a successful switch or keep a selection that would take effect only after a reinstall
        // at the same path.
        if !selected(&next, tool, &id)
            || choice
                .preview
                .as_ref()
                .is_some_and(|dir| !next.can_present_preview(dir))
        {
            return Err(LayerglassError::NotScanned);
        }
        self.adopt(&reading, choice, &next)?;
        self.hand_if(|scan| selected(scan, tool, &id))
    }

    /// On the first request, reuses a matching scan without reporting progress if `is_ready` allows
    /// it. Otherwise scans again. Intermediate results never become snapshots that allow file
    /// operations.
    pub fn scan_reporting(
        &self,
        progress: Arc<dyn ScanProgress>,
    ) -> Result<Arc<Snapshot>, LayerglassError> {
        let _operation = self.operation();
        let discovered = |tools| progress.found_tools(tools);
        if self.window.handed().is_some() {
            self.reading().read(None, discovered)?;
        } else {
            self.share_reading()?;
            self.reading().read_or_reuse(discovered)?;
        }
        self.hand_latest()
    }

    /// Returns the latest scan's snapshot after a file change notification, along with visible
    /// changes since the last report delivered to the UI. `shown` identifies the setup on screen
    /// for each tool. The rules layer handles the comparison (`rules::report_change`). Fails before
    /// the first read.
    pub fn update(&self, shown: Vec<ShownSetup>) -> Result<ReportUpdate, LayerglassError> {
        // Lock the report delivered to the UI before reading the latest scan. See `hand_latest`.
        let mut handed = self.window.handed();
        let snapshot = self.latest_snapshot()?;
        let before = handed.replace(PublishedConfiguration::from_scan(&snapshot.scan));
        drop(handed);
        // If the UI hasn't received a report yet, there's nothing to compare and nothing to flash.
        let change = before.map_or_else(ReportChange::default, |before| {
            report_change(&before.report, snapshot.scan.report(), &shown)
        });
        Ok(ReportUpdate { snapshot, change })
    }
}

impl Core {
    /// Returns the reading this window currently uses.
    pub(crate) fn reading(&self) -> Arc<Reading> {
        Arc::clone(&self.reading.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Returns the latest scan, or `NotScanned` if the window is inactive or hasn't read anything
    /// yet.
    pub(crate) fn last(&self) -> Result<Arc<Scan>, LayerglassError> {
        self.window.ensure_active()?;
        self.reading().latest().ok_or(LayerglassError::NotScanned)
    }

    /// Rescans using the current list of manually added folders and notifies the other windows
    /// sharing this reading.
    pub(crate) fn read_again(&self) -> Result<(), LayerglassError> {
        self.window.ensure_active()?;
        let reading = self.reading();
        reading.read(None, |_| {})?;
        reading.tell_windows(Some(&self.window));
        self.window.ensure_active()
    }

    /// Delivers the latest scan's snapshot to the UI and records its report for the next `update`
    /// comparison. Locks the record before reading the latest scan. Since scans only get newer, a
    /// slower call can't replace the recorded report with an older one.
    pub(crate) fn hand_latest(&self) -> Result<Arc<Snapshot>, LayerglassError> {
        self.hand_if(|_| true)
    }

    /// Delivers the latest scan to the UI like `hand_latest`, but only if the scan matches
    /// `wanted`. Otherwise returns `NotScanned` and leaves the record intact so the UI can still
    /// detect changes with `update`.
    fn hand_if(
        &self,
        wanted: impl FnOnce(&Scan) -> bool,
    ) -> Result<Arc<Snapshot>, LayerglassError> {
        let mut handed = self.window.handed();
        let snapshot = self.latest_snapshot()?;
        if !wanted(&snapshot.scan) {
            return Err(LayerglassError::NotScanned);
        }
        *handed = Some(PublishedConfiguration::from_scan(&snapshot.scan));
        Ok(snapshot)
    }

    /// Returns the latest scan's snapshot with this window's current access ID.
    fn latest_snapshot(&self) -> Result<Arc<Snapshot>, LayerglassError> {
        let (scan, generation) = self
            .reading()
            .latest_for(&self.window)
            .ok_or(LayerglassError::NotScanned)?;
        self.window.ensure_active()?;
        Ok(Arc::new(Snapshot {
            data_folder: self.machine.data_folder.clone(),
            scan,
            generation,
            access: Arc::clone(&self.window.access),
            retired: Arc::clone(&self.window.retired),
            volumes: Arc::clone(&self.machine.volumes),
        }))
    }

    /// Switches to another window's reading with the same options before this window's first read.
    /// If the other window is still running its first scan, `read_or_reuse` waits for it.
    fn share_reading(&self) -> Result<(), LayerglassError> {
        let own = self.reading();
        let readings = self.machine.readings();
        let choice = own.choice().clone();
        let Some(other) = readings.join(&self.window, &choice, &own, false) else {
            return Ok(());
        };
        self.move_to(&other)?;
        let watching = own.remove_window(&self.window);
        drop(readings);
        drop(watching);
        Ok(())
    }

    /// Switches to another window's reading if it uses `choice` and returns whether the switch
    /// happened. The caller holds `operation` and the turn for `reading`.
    pub(crate) fn join(
        &self,
        reading: &Arc<Reading>,
        choice: &Choice,
    ) -> Result<bool, LayerglassError> {
        let readings = self.machine.readings();
        let Some(other) = readings.join(&self.window, choice, reading, true) else {
            return Ok(false);
        };
        self.move_to(&other)?;
        let watching = reading.remove_window(&self.window);
        drop(readings);
        drop(watching);
        self.keep_watching(&other);
        Ok(true)
    }

    /// Adopts `choice` and the freshly computed `scan` for those options. If only this window uses
    /// the reading, updates it in place and moves the watcher with it. Otherwise creates a separate
    /// reading so other windows keep theirs. The caller holds `operation` and the turn for
    /// `reading`.
    pub(crate) fn adopt(
        &self,
        reading: &Arc<Reading>,
        choice: Choice,
        scan: &Arc<Scan>,
    ) -> Result<(), LayerglassError> {
        let mut readings = self.machine.readings();
        if reading.is_used_only_by(&self.window) {
            // Keep the list locked until both the options and the scan have changed so a window
            // can't join with new options and get an old scan.
            reading.change(&self.window, choice)?;
            reading.store(scan)?;
            drop(readings);
            reading.follow(scan);
            return self.window.ensure_active();
        }
        let own = readings.open(&self.machine, choice, &self.window);
        own.store(scan)?;
        self.move_to(&own)?;
        let watching = reading.remove_window(&self.window);
        drop(readings);
        drop(watching);
        self.keep_watching(&own);
        Ok(())
    }

    /// Switches the window to `next`. Revokes previous snapshots when the active clients change or
    /// a previously registered folder is missing from the new scan.
    fn move_to(&self, next: &Arc<Reading>) -> Result<(), LayerglassError> {
        // Holding this lock ensures report delivery sees the reading either before or after the
        // switch.
        let _handed = self.window.handed();
        let mut current = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        self.window.ensure_active()?;
        if let Some(old) = current.latest()
            && next.latest().is_some_and(|new| revokes(&old, &new))
        {
            self.window.revoke_snapshots();
        }
        *current = Arc::clone(next);
        Ok(())
    }

    /// Starts watching files in the new reading if the window already expects notifications.
    fn keep_watching(&self, reading: &Arc<Reading>) {
        if self.window.is_listening() {
            reading.start_watching();
        }
    }
}

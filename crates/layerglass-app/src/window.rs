//! Tracks a window's access, the report on screen, and the recipient of change notifications.
//! Windows with the same read options share a [`Reading`](crate::reading::Reading) for scanning and
//! file watching. Deactivating one window, switching its client, or previewing a temporary project
//! leaves other windows unaffected.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use layerglass_core::Scan;
use layerglass_core::model::{Report, ToolInstallation};

use crate::{ChangeListener, LayerglassError};

/// The report and tool list delivered to a window. Keeps only the data needed for comparison
/// without extending the lifetime of old scans or directory access grants.
pub(crate) struct PublishedConfiguration {
    /// Files and settings for each tool, used to compute differences and locate items.
    pub(crate) report: Arc<Report>,
    /// Installation evidence can appear, disappear, or change independently for different clients
    /// of the same tool.
    installations: Vec<ToolInstallation>,
    /// Reauthorizing even the same directory requires revoking access to old content.
    preview: Option<u64>,
}

impl PublishedConfiguration {
    /// Records the `scan` delivered to the window under the same lock as snapshot delivery so
    /// successive scans can't get mixed up.
    pub(crate) fn from_scan(scan: &Scan) -> Self {
        Self {
            report: scan.shared_report(),
            installations: scan.installations().to_vec(),
            preview: scan.preview_generation(),
        }
    }

    /// Checks whether `scan` contains any changes visible to the window.
    pub(crate) fn changed(&self, scan: &Scan) -> bool {
        self.preview != scan.preview_generation()
            || self.installations != scan.installations()
            || self.report.as_ref() != scan.report()
    }
}

/// One window's authorization, displayed report, and notification handler.
#[derive(Default)]
pub(crate) struct Window {
    /// Whether the window is permanently inactive. Snapshots it delivers share this flag.
    pub(crate) retired: Arc<AtomicBool>,
    /// The access ID. Each increment prevents this window's older snapshots from opening files,
    /// searching, or revealing secrets.
    pub(crate) access: Arc<AtomicU64>,
    /// The last report delivered to the UI, used for comparison on the next refresh.
    handed: Mutex<Option<PublishedConfiguration>>,
    /// The recipient of report change notifications, or `None` before `watch` or after window
    /// deactivation.
    listener: Mutex<Option<Arc<dyn ChangeListener>>>,
}

impl Window {
    /// Checks whether the window has been deactivated.
    pub(crate) fn is_retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    /// Prevents inactive windows from receiving any more results.
    pub(crate) fn ensure_active(&self) -> Result<(), LayerglassError> {
        if self.is_retired() {
            Err(LayerglassError::NotScanned)
        } else {
            Ok(())
        }
    }

    /// Invalidates this window's previous snapshots.
    pub(crate) fn revoke_snapshots(&self) {
        self.access.fetch_add(1, Ordering::AcqRel);
    }

    /// Locks the last report delivered to the UI. While the lock is held, the window can't switch
    /// readings or receive another report.
    pub(crate) fn handed(&self) -> MutexGuard<'_, Option<PublishedConfiguration>> {
        self.handed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registers the first listener and returns whether registration succeeded. Rejects later calls
    /// and any registration after deactivation.
    pub(crate) fn listen(&self, listener: Arc<dyn ChangeListener>) -> bool {
        let mut current = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_retired() || current.is_some() {
            return false;
        }
        *current = Some(listener);
        true
    }

    /// Checks whether a listener is registered.
    pub(crate) fn is_listening(&self) -> bool {
        self.listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Releases the listener on deactivation.
    pub(crate) fn stop_listening(&self) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Notifies the window if `scan` differs from the report on screen. Compares against the last
    /// delivered report because other operations can rescan and the UI may still need to fetch the
    /// report from a previous notification. Comparing with the previous scan could miss changes.
    /// Skips notification if the UI has no report yet because it will request one shortly.
    pub(crate) fn tell_if_changed(&self, scan: &Scan) {
        let news = self
            .handed()
            .as_ref()
            .is_some_and(|shown| shown.changed(scan));
        if !news || self.is_retired() {
            return;
        }
        // Release all locks before notifying the listener. It may call `update` on this very
        // thread.
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(listener) = listener {
            listener.changed();
        }
    }
}

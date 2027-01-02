// The configuration module also watches system preferences and updates the snapshot and sidebar in request order.
import Foundation

extension ConfigurationModel {
    /// Registers system preference observers once file watching is ready.
    func startWatching() {
        guard let core, !UnitTestHost.active else { return }
        Task { [weak self] in
            await self?.watch()
            guard let self, !retired, self.core === core, preferenceWatchers.isEmpty else { return }
            preferenceWatchers = SystemPreferenceWatcher.start(unitTestHost: UnitTestHost.active) { [weak self] in
                Task { @MainActor [weak self] in
                    self?.lookAgain()
                }
            }
        }
    }

    /// Asks the core to scan again when the app returns to the foreground or a watched preference changes. The core
    /// still coalesces requests at its usual interval and notifies the interface only when the report changes.
    func lookAgain() {
        guard let core else { return }
        Task.detached(priority: .utility) {
            core.lookAgain()
        }
    }

    /// Queues `work` after the current refresh and before the next one. Folder additions, removals, and file changes
    /// all replace the report. Serializing them keeps an older report from arriving late and overwriting a newer one.
    /// Returns the result of `work`.
    func inTurn<Value: Sendable>(_ work: @escaping @MainActor () async -> Value) async -> Value {
        let previous = refreshing
        let mine = Task { @MainActor in
            await previous?.value
            return await work()
        }
        refreshing = Task { _ = await mine.value }
        return await mine.value
    }

    /// Uses the same queue, but waits and runs `read` in the background before passing the result to `then` on the main
    /// thread. The read can start without waiting for the window to redraw after a selection. Reserves a place at call
    /// time so later refreshes always follow it.
    func inTurn<Reading: Sendable>(
        _ read: @escaping @Sendable () -> Reading, then: @escaping @MainActor (Reading) async -> Void
    ) {
        let previous = refreshing
        let reading = Task.detached(priority: .userInitiated) {
            await previous?.value
            return await withFileWatcherPriority(read)
        }
        refreshing = Task { await then(reading.value) }
    }

    /// When the core reports a change, fetches the latest report and visible differences, replaces the report, and
    /// recalculates the sidebar. Briefly highlights changed rows and names the changed file at the bottom. Handles
    /// closely spaced notifications in order so the latest report takes effect last.
    func refresh() {
        guard let core else { return }
        refreshNeeded = true
        guard !refreshScheduled else { return }
        refreshScheduled = true
        let previous = refreshing
        refreshing = Task {
            await previous?.value
            guard !retired else { return }
            refreshNeeded = false
            defer {
                refreshScheduled = false
                if refreshNeeded { refresh() }
            }
            let shown = self.shown
            let update = try? await Task.detached(priority: .userInitiated) {
                try core.update(shown: shown)
            }.value
            // If the update is unexpectedly unavailable, leave the screen unchanged and retry on the next notification
            // or return to the foreground.
            guard let update else { return }
            await replaceSnapshot(update.snapshot, refreshingVisible: true)
            // The user may switch setups while the sidebar loads. Notices based on the old selection would no longer
            // match the screen.
            guard !retired, self.shown == shown, !Task.isCancelled else { return }
            changes.show(update.change)
        }
    }
}

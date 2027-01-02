// The app reads and writes one set of general preferences. Each window keeps its own browsing position, search, detail
// view, and temporary folder access.
import Foundation
import Observation

/// Preferences shared by Settings, menus, and all work windows. Reconfigures windows only when preferences load or a
/// module is enabled or disabled.
@Observable @MainActor
final class WindowPreferences {
    /// The test host skips system preferences. The registry holds only weak references to windows so it doesn't keep
    /// their data alive after they close.
    @ObservationIgnored private let defaults: UserDefaults?
    @ObservationIgnored private let windows = NSHashTable<WindowState>.weakObjects()
    /// The system's main menu doesn't observe SwiftUI models, so it needs an explicit notification to refresh its
    /// commands.
    @ObservationIgnored var commandsChanged: (() -> Void)?
    /// Module switches the user changed during this run, keyed by module ID. Other switches use system preferences.
    private var switches: [String: Bool] = [:]
    /// The last set of general preferences read successfully from disk, plus changes confirmed during this run.
    private(set) var value: Preferences?
    var appearance: Appearance { value?.appearance ?? .system }
    /// Progress shared by the initial load and retries after a failed read.
    private(set) var loading = true
    /// The app is waiting for the user to retry a failed preference read or write.
    private(set) var failed = false
    /// Quitting and switching languages both wait for accepted preference changes to finish saving.
    @ObservationIgnored private(set) var saving: Task<Void, Never>?
    /// Shows only the result of the last save.
    @ObservationIgnored private var revision = 0

    /// Only the production app supplies the local preference store.
    init(defaults: UserDefaults? = nil) {
        self.defaults = defaults
    }

    /// Whether the module with ID `module` is enabled. Defaults to enabled. Storing switches separately lets the app
    /// decide whether to start a module before other preferences finish loading.
    func isEnabled(_ module: String) -> Bool {
        switches[module] ?? defaults?.object(forKey: Self.key(of: module)) as? Bool ?? true
    }

    /// Enables or disables a module. Disabling revokes its access in every window. Enabling it again sets it up only in
    /// windows that are still open.
    func setEnabled(_ enabled: Bool, for module: String) {
        guard isEnabled(module) != enabled else { return }
        switches[module] = enabled
        defaults?.set(enabled, forKey: Self.key(of: module))
        reconcileWindows()
    }

    /// The system preference key for a module switch. For example, `configuration` maps to `ConfigurationEnabled`.
    private static func key(of module: String) -> String {
        module.prefix(1).uppercased() + module.dropFirst() + "Enabled"
    }

    /// Lets a new window use the loaded preferences without reading from disk again.
    func register(_ window: WindowState) {
        windows.add(window)
        window.reconcile()
    }

    /// When a module is disabled, ends searches, dismisses pickers, and revokes folder access in each window before
    /// removing the module's commands from the main menu.
    private func reconcileWindows() {
        for window in windows.allObjects { window.reconcile() }
        commandsChanged?()
    }

    /// Directory registrations apply to this Mac. The window that submitted the change successfully already has the new
    /// report. Each other window rechecks its own sources.
    func lookAgain(except source: any WindowModule) {
        for window in windows.allObjects {
            for module in window.modules where module.running && module !== source { module.lookAgain() }
        }
    }

    /// Reads app preferences first. The test host starts with isolated values in memory and never accesses the current
    /// user's files.
    func load() {
        guard !UnitTestHost.active else { return }
        loading = true
        // The main thread stays busy during launch. Start reading in the background now and wait for the main thread
        // only to apply the result.
        let reading = Task.detached(priority: .userInitiated) {
            try? readAppPreferences(volumes: mountedVolumesForApp())
        }
        Task { restore(await reading.value) }
    }

    /// Leaves the original file intact if the initial read fails. Any window can retry.
    func restore(_ saved: Preferences?) {
        loading = false
        failed = saved == nil
        value = saved
        reconcileWindows()
    }

    /// Rereads the original file after a failed read. After a failed write, retries only the choices confirmed in this
    /// process.
    func retry() {
        guard !loading else { return }
        if value == nil { load() } else { save() }
    }

    /// The app's appearance is independent of whether Configuration is enabled or has a snapshot.
    func setAppearance(_ appearance: Appearance) {
        value?.appearance = appearance
        save()
    }

    /// Merges only the choices this window changed. Switching tools mustn't revert a directory selection another window
    /// just made.
    func saveSelection(from previous: Preferences, to next: Preferences) {
        guard var merged = value else { return }
        if previous.selectedTool != next.selectedTool { merged.selectedTool = next.selectedTool }
        let removed = previous.shown.filter { !next.shown.contains($0) }
        let added = next.shown.filter { !previous.shown.contains($0) }
        let changed = Set((removed + added).map(\.tool))
        merged.shown.removeAll { changed.contains($0.tool) }
        merged.shown.append(contentsOf: added)
        value = merged
        save()
    }

    /// Both system quit requests and relaunches for language changes wait for the latest save. If it fails, this
    /// process retains the user's choices.
    func flush() async -> Bool {
        while let pending = saving { await pending.value }
        return !failed || value == nil
    }

    /// Writes one set of preferences at a time so old values can't overwrite newer choices. Allows a retry if a write
    /// fails.
    private func save() {
        guard let value, !UnitTestHost.active else { return }
        let previous = saving
        revision += 1
        saving = Task { [weak self, revision] in
            await previous?.value
            let success = await Task.detached(priority: .utility) {
                (try? saveAppPreferences(volumes: mountedVolumesForApp(), value: value)) != nil
            }.value
            guard let self, self.revision == revision else { return }
            failed = !success
            saving = nil
        }
    }
}

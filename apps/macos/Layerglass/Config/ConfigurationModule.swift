// Entry point for Configuration in one window. The window uses WindowModule to start, stop and display it. This code
// restores the user's place and selections.
import Observation
import SwiftUI

/// Creates a new ConfigurationModel and rereads from disk on every start. After stopping, keeps only the user's place
/// on ordinary pages and the selected tool, directory and client.
@Observable @MainActor
final class ConfigurationModule: WindowModule {
    let id = "configuration"
    /// Preferences shared across windows that determine whether the module is enabled and save the user's choices.
    private let settings: WindowPreferences
    /// The shared scope this module picks up when it becomes visible and passes on when the user leaves.
    private let scope: WindowScope
    /// Whether the window is showing this module. Stopping a hidden module must preserve the scope another module left
    /// behind.
    @ObservationIgnored private var showing = false
    /// The active configuration browser, or nil after it stops.
    private(set) var model: ConfigurationModel?
    /// The page to restore on the next start, excluding temporary projects and details.
    @ObservationIgnored private var position = Navigation()
    /// The tool and configuration directory selected in this window. A fresh report must still confirm them on restore.
    @ObservationIgnored private var choices: Preferences?
    /// Client IDs selected in this window. Keeps neither installation paths nor access grants.
    @ObservationIgnored private var selectedClients: [ToolId: String] = [:]
    /// Cleanup of the watcher from the previous run. The next read waits for cleanup to finish.
    @ObservationIgnored private var cleanup: Task<Void, Never>?
    @ObservationIgnored var didStop: (() -> Void)?
    @ObservationIgnored var runCommand: ((ModuleCommand) -> Void)?

    /// Stores only the shared preferences and scope without reading from disk.
    init(settings: WindowPreferences, scope: WindowScope) {
        self.settings = settings
        self.scope = scope
        scope.changed = { [weak self] in self?.followScope() }
    }

    // See WindowModule for the meaning of the following members. Most forward directly to the active configuration
    // browser.

    var title: String { String(localized: "Configuration") }
    var symbol: String { "slider.horizontal.3" }
    var enabled: Bool { settings.isEnabled(id) }
    var available: Bool { enabled && settings.value != nil }
    var running: Bool { model != nil }
    var loading: Bool { model?.phase == .loading }

    /// Rediscovers sources on disk every time without using an old report as a placeholder.
    func start() {
        guard model == nil, available, let preferences = settings.value else { return }
        let next = ConfigurationModel()
        next.restorePreferences(choices ?? preferences)
        next.selectedClients = selectedClients
        next.registrationsChanged = { [weak self] in
            guard let self else { return }
            settings.lookAgain(except: self)
        }
        next.navigation = position
        choices = choices ?? preferences
        next.saveSelection = { [weak self, weak next] in
            guard let self, let next, model === next, let previous = choices else { return }
            var changed = previous
            changed.shown = next.shown
            changed.selectedTool = next.preferredTool
            choices = changed
            settings.saveSelection(from: previous, to: changed)
        }
        model = next
        adoptScope()
        if !showing { next.leave() }
        next.start(after: cleanup)
    }

    func willShow() {
        showing = true
        model?.left = nil
        adoptScope()
    }

    func willLeave() {
        publishScope()
        showing = false
        model?.leave()
    }

    /// Records the current scope so the next module shown can pick up where this one left off.
    private func publishScope() {
        if showing, let current = model?.scopeSelection { scope.selection = current }
    }

    /// Adopts the previous module's scope. Does nothing if it matches the current scope.
    private func adoptScope() {
        if showing, let wanted = scope.selection { model?.adopt(wanted) }
    }

    /// Updates the sidebar kinds to follow the scope of the other module on display.
    private func followScope() {
        if !showing, let wanted = scope.selection { model?.follow(wanted) }
    }

    /// Ends access before releasing view state. This revokes access to the temporary project and removes its pages from
    /// history.
    func stop() {
        guard let old = model else { return }
        publishScope()
        var ordinary = old.navigation
        if let temporary = old.sidebarData?.preview { ordinary.close(.project(temporary.project)) }
        ordinary.clearDetails()
        position = ordinary
        selectedClients = old.selectedClients
        cleanup = old.retire(after: cleanup)
        model = nil
        didStop?()
    }

    /// Retries a failed initial read while keeping the user's place and selected tool.
    func restart() {
        stop()
        start()
    }

    func lookAgain() { model?.lookAgain() }
    func hideSecrets() { model?.disclosure += 1 }
    func settle() async { await model?.refreshing?.value }

    var windowTitle: String? { model?.windowTitle }
    var canGoBack: Bool { model?.windowNavigation.back == true }
    var canGoForward: Bool { model?.windowNavigation.forward == true }
    func move(by step: Int) { model?.move(by: step) }
    /// Accepts commands even while stopped. The window restores itself before running them.
    var acceptsCommands: Bool { model?.canUseCurrentScope ?? true }
    var searching: Bool {
        get { model?.searching == true }
        set { model?.searching = newValue }
    }
    var expanded: Bool {
        get { model?.configurationExpanded == true }
        set { model?.configurationExpanded = newValue }
    }

    /// The system list may deliver an old selection after the window reopens. Accepts events only from the same
    /// Configuration instance.
    var selection: Binding<AnyHashable?> {
        let shown = model
        return Binding { [weak shown] in
            shown?.sidebarSelection.map(AnyHashable.init)
        } set: { [weak self, weak shown] page in
            guard let shown, self?.model === shown else { return }
            shown.sidebarSelection = page?.base as? KindTab
        }
    }

    var sidebarRows: AnyView { AnyView(ConfigurationSidebar(module: self)) }
    var toolbar: AnyView { AnyView(ConfigurationToolbar(module: self)) }
    func page(width: CGFloat) -> AnyView { AnyView(ConfigurationPage(module: self, width: width)) }
    var searchPanel: AnyView {
        guard let model else { return AnyView(EmptyView()) }
        return AnyView(SearchPalette().environment(model))
    }

    var commands: [ModuleCommand] { [inspection] }
    var statusText: String? {
        guard let model else { return nil }
        if let failure = model.failure { return failure }
        return model.phase == .loading || model.refreshScheduled ? String(localized: "Reading the configuration…") : nil
    }
    func settings(show: @escaping () -> Void, close: @escaping () -> Void) -> AnyView {
        AnyView(ConfigurationSettings(module: self, show: show, close: close))
    }

    private var inspection: ModuleCommand {
        ModuleCommand(title: String(localized: "Inspect project…"), symbol: "folder.badge.questionmark", key: "o") {
            [weak self] window in self?.inspectProject(in: window)
        }
    }

    /// Runs when the user chooses to inspect a project temporarily in the scope list. The window waits for the popover
    /// to close before opening the picker.
    func requestInspection() { runCommand?(inspection) }

    /// Lets the user choose a project folder in `window` for temporary inspection. Ignores the result if the window
    /// hides, the user switches away or the module stops while the picker is open.
    private func inspectProject(in window: NSWindow) {
        guard let model else { return }
        model.inspectingProject = true
        model.endWindowInteraction()
        // Attach the picker after the button callback returns so it doesn't compete for focus with the closing scope
        // popover.
        Task { [weak self, model] in
            defer { model.inspectingProject = false }
            guard self?.model === model, !model.retired, window.isKeyWindow,
                let path = await FolderPanel.chooseProject(in: window),
                self?.model === model, !model.retired
            else { return }
            model.inspectionProblem = await model.previewProject(at: path)
        }
    }
}

// The entry point for Improve in a window. The window shell uses WindowModule to start, stop, and show it. The previous
// module supplies the scope.
import Observation
import SwiftUI

/// Creates a new ImproveModel and reloads sessions on each start. The window keeps its browsing history, tool and
/// folder choices, unsent messages and pending actions while the module is stopped.
@Observable @MainActor
final class ImproveModule: WindowModule {
    let id = "improve"
    /// Preferences shared across windows that enable or disable the module and store the user's tool and folder
    /// choices.
    private let settings: WindowPreferences
    /// Receives the scope here when switching modules and passes it on when leaving.
    private let scope: WindowScope
    private let reviews: ReviewCenter
    /// The active browsing model, cleared when the module stops.
    private(set) var model: ImproveModel?
    /// The window's browsing history, retained even while the module is stopped.
    @ObservationIgnored private var visits: ImproveVisits?
    /// The folders and clients in use when the module stopped. Changes by other modules while it's stopped invalidate
    /// saved targets in the browsing history.
    @ObservationIgnored private var left: (shown: [ShownSetup], clients: [ToolId: String])?
    /// The tools and folders last saved by this window. The next save writes only changes.
    @ObservationIgnored private var saved: Preferences?
    /// Whether this window is showing the module. Stopping a hidden module must preserve the scope left by another
    /// module.
    private(set) var showing = false
    /// Cleanup from the previous stop. The next core opens only after cleanup finishes.
    @ObservationIgnored private var cleanup: Task<Void, Never>?
    @ObservationIgnored var didStop: (() -> Void)?
    @ObservationIgnored var runCommand: ((ModuleCommand) -> Void)?

    /// Stores the shared preferences and scope without reading from disk.
    init(settings: WindowPreferences, scope: WindowScope, reviews: ReviewCenter) {
        self.reviews = reviews
        self.settings = settings
        self.scope = scope
    }

    // See WindowModule for the meaning of the following members. Most forward directly to the active browsing model.

    var title: String { String(localized: "Improve") }
    var symbol: String { "lightbulb" }
    var enabled: Bool { settings.isEnabled(id) }
    var available: Bool { enabled && settings.value != nil }
    var running: Bool { model != nil }
    var badge: Int { (model?.reachable(reviews.pending) ?? reviews.pending).reduce(0) { $0 + Int($1.count) } }
    var loading: Bool { model?.phase == .loading }

    /// Starts with the saved tool and folder when no other module has supplied a scope.
    func start() {
        guard model == nil, available, let preferences = settings.value else { return }
        let selection = scope.selection
        let shown = selection?.shown ?? preferences.shown
        let clients = selection?.clients ?? [:]
        let visits = visits ?? ImproveVisits(tool: selection?.tool ?? preferences.selectedTool)
        self.visits = visits
        if let left, left.shown != shown || left.clients != clients {
            visits.history.updateAll { $0.forgetSetup() }
        }
        let next = ImproveModel(visits: visits, shown: shown, clients: clients, reviews: reviews)
        saved = preferences
        next.selectionChanged = { [weak self, weak next] in
            guard let self, let next, model === next, let previous = saved else { return }
            publishScope()
            var changed = previous
            changed.shown = next.shown
            changed.selectedTool = next.place.tool ?? previous.selectedTool
            saved = changed
            settings.saveSelection(from: previous, to: changed)
        }
        model = next
        adoptScope()
        next.start(after: cleanup)
    }

    /// Ends access before releasing the list and open session.
    func stop() {
        guard let old = model else { return }
        publishScope()
        left = (old.shown, old.clients)
        cleanup = old.retire(after: cleanup)
        model = nil
        didStop?()
    }

    /// Retries a failed initial read while preserving the browsing position.
    func restart() {
        stop()
        start()
    }

    /// Users select clients only in the configuration module. Reopens the core when the client changes so both modules
    /// can share a scan.
    func willShow() {
        // The module isn't visible yet, so stopping the old core won't overwrite the incoming scope.
        if let model, let wanted = scope.selection, wanted.clients != model.clients { restart() }
        showing = true
        adoptScope()
    }

    func willLeave() {
        publishScope()
        showing = false
    }

    /// Records the current scope so the next visible module can pick up where this one left off.
    private func publishScope() {
        if showing, let current = model?.scopeSelection { scope.selection = current }
    }

    /// Adopts the scope left by the previous module. Changes nothing if the scopes already match.
    private func adoptScope() {
        if showing, let wanted = scope.selection { model?.adopt(wanted) }
    }

    func lookAgain() { model?.lookAgain() }
    /// Secrets in sessions always stay masked, so there's nothing to hide.
    func hideSecrets() {}
    func settle() async { await model?.reading?.value }

    var windowTitle: String? { model?.windowTitle }
    var canGoBack: Bool { model?.history.canGoBack == true }
    var canGoForward: Bool { model?.history.canGoForward == true }
    func move(by step: Int) { model?.move(by: step) }
    var acceptsCommands: Bool { model?.phase == .ready }
    var canSearch: Bool { model?.canFind == true }
    /// The search field is on the page. The search command focuses it without opening a separate panel.
    var searching: Bool {
        get { false }
        set { if newValue { model?.find() } }
    }
    var expanded: Bool {
        get { model?.expanded == true }
        set { model?.expanded = newValue }
    }

    /// The system list can deliver an old selection after the window reopens. Accepts events only from the same run.
    var selection: Binding<AnyHashable?> {
        let shown = model
        return Binding { [weak shown] in
            guard let shown, shown.expanded else { return nil }
            return AnyHashable(shown.place.page)
        } set: { [weak self, weak shown] row in
            guard let shown, self?.model === shown, let page = row?.base as? ImproveSection else { return }
            shown.show(page)
        }
    }

    var sidebarRows: AnyView { AnyView(ImproveSidebar(module: self)) }
    var toolbar: AnyView { AnyView(ImproveToolbar(module: self)) }
    func page(width: CGFloat) -> AnyView { AnyView(ImprovePage(module: self, width: width)) }
    var searchPanel: AnyView { AnyView(EmptyView()) }

    var commands: [ModuleCommand] { [] }
    /// The menu bar also shows any read or watch problems in the current module.
    var statusText: String? {
        if case .failed(let reason) = model?.phase { return reason }
        return model?.changes.notice?.text
    }
    func settings(show: @escaping () -> Void, close: @escaping () -> Void) -> AnyView { AnyView(EmptyView()) }
}

/// Page names shared by the sidebar, window title, and history.
enum ImproveSection: String, CaseIterable {
    case sessions, suggestions, results

    var title: String {
        switch self {
        case .sessions: String(localized: "Sessions")
        case .suggestions: String(localized: "Suggestions")
        case .results: String(localized: "Results")
        }
    }

    var symbol: String {
        switch self {
        case .sessions: "bubble.left.and.text.bubble.right"
        case .suggestions: "checklist"
        case .results: "clock.arrow.circlepath"
        }
    }
}

/// VoiceOver reads the suggestion count with the title and skips the icon and number on the right to avoid repetition.
/// During a review or edit, the corresponding row shows a spinner.
struct ImproveSidebar: View {
    let module: ImproveModule

    /// Keeps work in progress visible in the sidebar after the user leaves the page.
    private func isWorking(_ page: ImproveSection, _ state: ReviewState?) -> Bool {
        switch page {
        case .sessions: false
        case .suggestions:
            state?.runs.contains { if case .running = $0.state { true } else { false } } == true
                || state?.suggestions.contains { $0.openTurn != nil } == true
        case .results: state?.suggestions.contains { if case .changing = $0.status { true } else { false } } == true
        }
    }

    /// The count and status VoiceOver announces, matching the number and spinner on screen.
    private func spoken(_ count: Int, working: Bool) -> String {
        [count > 0 ? count.formatted() : nil, working ? String(localized: "In progress") : nil]
            .compactMap(\.self).joined(separator: ", ")
    }

    var body: some View {
        if let model = module.model {
            ForEach(ImproveSection.allCases, id: \.self) { page in
                let count = page == .suggestions ? model.reviews.pending.count : 0
                let working = isWorking(page, model.reviews.state)
                SidebarRow(
                    symbol: page.symbol, title: Text(verbatim: page.title), identifier: "improve:\(page.rawValue)",
                    count: count > 0 ? count : nil, spokenValue: Text(verbatim: spoken(count, working: working))
                ) {
                    EmptyView()
                } status: {
                    if working { ProgressView().controlSize(.mini) }
                }
                .contentShape(Rectangle())
                // While a session is open, "Sessions" is already selected, so the system won't report another
                // selection. Handle clicks here to return to the list. Enable the gesture only in this case because it
                // intercepts the list's own selection on macOS 26.
                .simultaneousGesture(
                    TapGesture().onEnded { model.show(.sessions) },
                    isEnabled: page == .sessions && module.showing && model.session != nil
                )
                .tag(SidebarItem(module: module.id, page: page))
            }
        }
    }
}

/// Scope and tool pickers in the toolbar, using the same controls as the configuration module.
struct ImproveToolbar: View {
    /// Hides the controls when the module stops.
    let module: ImproveModule

    /// Compresses the scope name first when space is tight so the tool name stays readable.
    var body: some View {
        if let model = module.model {
            HStack(spacing: 0) {
                ScopePicker(
                    choosing: Bindable(model).choosingScope,
                    project: model.projectTitle, current: model.place.project, projects: model.inventory.projects,
                    choose: model.openProject
                ) { _ in EmptyView() }
                ToolPicker(tools: model.tools, selected: model.place.tool, choose: model.openTool)
                    .layoutPriority(1)
            }
            .scopeControls()
            .disabled(model.phase != .ready)
        }
    }
}

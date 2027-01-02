// Each configuration browsing session owns its snapshot, selection, and refresh queue. ConfigurationModule manages app
// preferences and window restoration.
import Foundation
import Observation

/// The window's state.
@MainActor
@Observable
final class ConfigurationModel: ConfigurationWatching {
    /// Once the module stops, neither background callbacks nor system commands can reactivate this instance.
    private(set) var retired = false
    /// The main window saves tool and directory selections together with app preferences.
    @ObservationIgnored var saveSelection: (() -> Void)?
    /// Asks other windows to recheck saved registrations when a folder is added from either the tool page or Settings.
    @ObservationIgnored var registrationsChanged: (() -> Void)?
    /// Keeps only IDs of clients explicitly selected in this window that still exist. The core verifies them again on
    /// restore.
    @ObservationIgnored var selectedClients: [ToolId: String] = [:]
    /// The toolbar, File menu, and system menu bar share a single project picker and temporary scan.
    var inspectingProject = false
    /// Blocks a second authorization and new searches in the outgoing scope while the picker is open or a temporary
    /// project is being delivered or explicitly closed.
    var canUseCurrentScope: Bool { !retired && phase == .ready && !inspectingProject && !closingPreview && !switchingClient }
    /// The scope selector displays all failure reasons. Project paths stay out of the system menu bar.
    var inspectionProblem: String?
    /// Module expansion state belongs to this window alone. Collapsing preserves the selection on the right. Hiding and
    /// restoring the sidebar preserves expansion state.
    var configurationExpanded = true
    /// The current stage of reading configuration.
    enum Phase: Equatable {
        case loading
        case ready
        case failed(String)
    }

    /// Why the first read failed, or `nil` while it's running or after success.
    var failure: String? {
        if case .failed(let reason) = phase { reason } else { nil }
    }

    /// Freezes selection during a client switch so old read results can't overwrite the new selection.
    private(set) var switchingClient = false

    /// The core has already combined multiple entry points for the same installation.
    func clients(for tool: ToolId) -> [ToolClient] {
        currentSidebar?.installations.first { $0.name == tool.name }?.clients ?? []
    }

    /// If the selected client disappears, falls back in the new report's order without carrying over the old version
    /// number.
    func client(for tool: ToolId) -> ToolClient? {
        clients(for: tool).first
    }

    /// Ends the old query, clears detail history, and hides sensitive values when the client changes.
    func chooseClient(_ id: String, for tool: ToolId) {
        guard let core, canUseCurrentScope, clients(for: tool).contains(where: { $0.id == id }),
            id != client(for: tool)?.id
        else { return }
        switchingClient = true
        endWindowInteraction()
        panel.close()
        navigation.clearDetails()
        let selection = shown
        let version = reportVersion + 1
        inTurn {
            Result {
                let next = try core.selectClient(tool: tool, id: id)
                return try PreparedSnapshot(next, shown: selection, version: version)
            }
        } then: { [weak self] result in
            guard let self else { return }
            // Unlock selection in the same main-thread update as the new report so the toolbar and page redraw only
            // once.
            defer { switchingClient = false }
            guard !retired, !Task.isCancelled else { return }
            switch result {
            case .success(let next):
                selectedClients[tool] = id
                await publish(next)
                await loadSidebar(forgetting: true)
            case .failure:
                // The directory or installation may have disappeared during selection. Keep showing the most recently
                // verified target.
                changes.say(String(localized: "Couldn't switch clients. Still showing the previous one"), isProblem: true)
                core.lookAgain()
            }
        }
    }

    /// Owns the core and handles both opening it in the background and deactivating it from this window.
    @ObservationIgnored let opened = OpenedCore()
    /// The Rust core, or `nil` before opening, after deactivation, or when the home folder can't be found.
    var core: Core? { opened.core }
    var phase: Phase = .loading
    /// Tools already found in this scan. The tool page takes over when the full report becomes available.
    var startingTools: [ToolHeading] = []
    /// The latest report, or `nil` until the first read finishes.
    var report: Report?
    /// The scan snapshot paired with the report. Each background task retains it up front to use the same scan
    /// throughout the query.
    var snapshot: Snapshot?
    /// Projects for the scope picker, most recently used first. Projects without a timestamp come last. The rules
    /// break ties by name, then path.
    var projects: [ProjectRow] { currentSidebar?.projects ?? [] }
    /// Cached sidebar data and tool page references with the report and setup selections used to compute them.
    var sidebarData: SidebarData?
    /// The setup shown for each tool. Unlisted tools show their first setup. Changes go through `show(_:of:)`.
    var shown: [ShownSetup] = []
    /// Increments with each replacement report so the project page and search box request fresh data from the rules.
    var reportVersion = 0
    /// Whether opening a file or searching has already found a stale source and requested a refresh for this report.
    var refreshedVersion: Int?
    /// The tool page index of file metadata and items in displayed setups. The project page has its own index (see
    /// `index`).
    var baseIndex: ReportIndex { currentSidebar?.index ?? ReportIndex() }
    /// Increments on context changes. Secrets can appear only during the visit that requested them.
    var disclosure = 0
    /// Allows only one close request per temporary project.
    var closingPreview = false
    /// The tool page's "Used by" relationships, computed by `used_by` in the rules and keyed by target ID. The project
    /// page has its own set (see `usedBy`).
    var baseUsedBy: [String: [UsedBy]] { currentSidebar?.usedBy ?? [:] }
    /// Items and files on a tool page that another tool also reads, indexed first by the page's tool and then by item
    /// or file ID. The rules compute them in `shared_with`. The project page has its own set (see `sharedWith(_:)`).
    var baseShared: [ToolId: [String: [SharedWith]]] { currentSidebar?.shared ?? [:] }
    /// Project page data, or `nil` outside the project page or until calculation finishes.
    var projectData: ProjectData?
    /// The initial tool for This Mac. Project selections come only from the bounded visit history.
    var preferredTool: ToolId?

    /// Publishes only when the selector or history buttons need to change. The initial screen and empty history share a
    /// starting position.
    private(set) var windowNavigation = WindowNavigation(Navigation())

    /// History retains the tool and kind but excludes source text and unmasked credentials.
    var navigation = Navigation() {
        didSet {
            // Closing a temporary project can remove an entire stretch of forward history even if the current page
            // stays the same.
            let controls = WindowNavigation(navigation)
            if windowNavigation != controls { windowNavigation = controls }
            let next = navigation.location
            // Restore details only when moving to another visit. Removing an earlier temporary project can shift
            // indices without changing the current page.
            guard next.visitID != oldValue.location.visitID else { return }
            // Tool changes, history, and search can navigate outside the sidebar. Expand to show the new location, but
            // don't expand automatically on refresh or when details close.
            if !configurationExpanded { configurationExpanded = true }
            disclosure += 1
            if let selected = next.tool, selected != preferredTool {
                preferredTool = selected
                saveSelection?()
            }
            if panel != next.panel { panel = next.panel }
            if case .item(let id) = panel.root { reveal = id }
        }
    }
    /// The location the user left in Configuration while another module is visible, or `nil` while Configuration is
    /// visible.
    @ObservationIgnored var left: LeftPlace?
    /// Tracks detail history, the current entry and whether the column fills the window. Closing or starting from a
    /// different entry clears the previous state. Selecting the current entry again preserves it (see
    /// `PanelOpening.swift`).
    var panel = PanelState() {
        didSet {
            if panel.entries != oldValue.entries { disclosure += 1 }
            if panel.root != oldValue.root {
                panelMemory.forget()
            } else if !panel.entries.starts(with: oldValue.entries) {
                // Appending an entry, toggling full width, or repeating a jump leaves all entries valid.
                panelMemory.keepOnly(panel.entries)
            }
            // Cancel pending list navigation on a page or kind change or when the user closes the detail column.
            if !panel.isOpen { reveal = nil }
        }
    }
    /// Remembers collapsed folders and scroll positions for entries viewed in the detail column.
    let panelMemory = PanelMemory()
    /// The detail column covers the page when the window is too narrow for both. The main content area (`MainAreaView`)
    /// records that here so the header can hide the "Fill the window" or "Restore" button when restoring the width is
    /// impossible.
    var panelSqueezed = false
    /// Each opening gets a fresh query, focus request, and session identity even when the native input control is
    /// reused.
    private(set) var searchSession = 0
    /// Pressing ⌘K again preserves text being typed. Explicitly closing search ends cross-scope searches.
    var searching = false {
        didSet {
            if searching && !oldValue { searchSession += 1 }
            if !searching { searchEverywhere = false }
        }
    }
    /// Search across tools and projects lasts only for the current search overlay.
    var searchEverywhere = false
    /// The target row for search, sharing or restored navigation. `WorkspaceScroll` clears the ID after scrolling to
    /// it.
    var reveal: String?
    /// Recent changes, including rows to highlight briefly and the notice at the bottom (`Refresh.swift`).
    let changes = Changes()
    /// The refresh in progress. The next refresh waits for it to finish so the later report always takes effect last
    /// (`refresh`).
    var refreshing: Task<Void, Never>?
    /// A refresh is waiting for a previous operation or delivering a result. New notifications coalesce into one
    /// follow-up read.
    var refreshScheduled = false
    /// Whether the watcher reported more changes after the current refresh began fetching data.
    @ObservationIgnored var refreshNeeded = false
    /// Observers for a fixed set of system preference keys. The window retains them to keep watching. Changes trigger a
    /// core rescan through `lookAgain`.
    @ObservationIgnored var preferenceWatchers: [SystemPreferenceWatcher] = []
    /// Numbers requests for the project list and related sidebar data. Only the latest request's result counts, even
    /// if an earlier request finishes later.
    var sidebarRequests = 0
    /// After a setup change or folder removal, pages for missing projects must be cleared when the project list
    /// arrives. Tracking cleanup here lets it survive a later request that replaces the original, such as a refresh
    /// after a file change.
    var forgetPending = false
    /// Why the latest project query failed. The page and detail view access it through `projectState(_:)`.
    var projectProblem: ProjectProblem?

    /// Shows the setup identified by `setup` for `tool`, or its first setup if `setup` is `nil`. Closes the detail
    /// column because it shows another setup, rebuilds the index, saves preferences, and recalculates the scope
    /// picker's projects and "Used by" relationships.
    @discardableResult
    func show(_ setup: String?, of tool: ToolId) -> Task<Void, Never> {
        selectSetup(setup, of: tool)
        return Task { await loadSidebar(forgetting: true) }
    }

    /// Switches the setup and its index. Directory additions and removals already run in the refresh queue, so the
    /// caller loads the sidebar once for all changes.
    func selectSetup(_ setup: String?, of tool: ToolId) {
        shown.removeAll { $0.tool == tool }
        if let setup {
            shown.append(ShownSetup(tool: tool, setup: setup))
        }
        panel.close()
        navigation.clearDetails()
        disclosure += 1
        saveSelection?()
    }

    /// Revokes access to unmasked values and cancels search when the main window leaves view. Keeps temporary projects
    /// the user retained and preserves reading history.
    func endWindowInteraction() {
        searching = false
        disclosure += 1
    }

    /// Cuts off all access synchronously and releases system watchers in the background. Previously accepted directory
    /// writes finish in order.
    func retire(after previous: Task<Void, Never>?) -> Task<Void, Never> {
        retired = true
        saveSelection = nil
        let old = opened.retire()
        old?.retire()
        preferenceWatchers.removeAll()
        refreshing?.cancel()
        refreshNeeded = false
        endWindowInteraction()
        panel.close()
        panelMemory.forget()
        sidebarRequests += 1
        snapshot = nil
        report = nil
        sidebarData = nil
        projectData = nil
        return Task.detached(priority: .utility) { [refreshing] in
            old?.finishWatching()
            await previous?.value
            await refreshing?.value
        }
    }

    /// Looks up report IDs in the project's index on a project page and the tool page index elsewhere. Project-specific
    /// versions of items take precedence. Until project data arrives, only file lookups are safe because other lookups
    /// would present local conclusions as project results.
    var index: ReportIndex {
        guard case .project(let id) = navigation.current else { return baseIndex }
        return projectData(for: id)?.index ?? baseIndex.filesOnly
    }

    /// Shows what uses each item and file. Uses project relationships on the project page and tool page relationships
    /// elsewhere.
    var usedBy: [String: [UsedBy]] {
        if case .project(let id) = navigation.current { return projectData(for: id)?.usedBy ?? [:] }
        return baseUsedBy
    }

    /// Lists other tools reading item or file `id` on this page. Overview has no such entries.
    func sharedWith(_ id: String) -> [SharedWith] {
        switch navigation.current {
        case .overview: []
        case .tool(let tool): baseShared[tool]?[id] ?? []
        case .project(let project): projectData(for: project)?.shared[id] ?? []
        }
    }

    /// The tool selected on the current page. File markers and search ranking use it to interpret the same file on tool
    /// and project pages.
    var currentTool: ToolId? {
        if let projectID { return projectTool(projectID) }
        if report != nil || !startingTools.isEmpty {
            let choices = selectableTools
            if let selected = windowNavigation.tool, choices.contains(selected) { return selected }
            if let preferredTool, choices.contains(preferredTool) { return preferredTool }
            if let report { return report.tools.first(where: { $0.status.available })?.id ?? choices.first }
            return startingTools.first(where: { $0.status.available })?.id ?? choices.first
        }
        if let selected = windowNavigation.tool { return selected }
        if let preferredTool { return preferredTool }
        return ToolId.supported.first
    }

    /// The tool with the given `id` in the report, or `nil` until the read finishes.
    func tool(_ id: ToolId) -> Tool? {
        report?.tools.first { $0.id == id }
    }

    /// Looks up only the setup ID selected by the rules. The same query handles invalid selections and the first open.
    func shownSetup(of tool: Tool) -> Setup? {
        guard let id = baseIndex.selected[tool.id] else { return nil }
        return tool.setups.first { $0.id == id }
    }

    /// During a directory switch, keeps a tool already found from appearing missing while the new index loads.
    func isLoadingSetup(for tool: Tool) -> Bool {
        (tool.status.available || (tool.status == .projectOnly && projectID != nil)) && currentSidebar == nil
    }

    /// The setup on the page for `tool`, or `nil` if it isn't installed. A missing tool's page says "Not found" and its
    /// sidebar entry lists no kinds. Checks installation first because the core keeps a default setup for Claude Code
    /// even when it isn't installed.
    func pageSetup(of tool: Tool) -> Setup? {
        (tool.status.available || (tool.status == .projectOnly && projectID != nil)) ? shownSetup(of: tool) : nil
    }

    /// The project with this ID in the scope picker, or `nil` if it isn't listed.
    func projectRow(_ id: String) -> ProjectRow? {
        currentSidebar?.project(id)
    }
}

// One run of Improve has its own core and snapshot, current scope and session, and back and forward history.
// SessionListing and OpenedSession hold session content.
import Foundation
import Observation

/// Tools and projects from one snapshot for the toolbar and lists.
struct ImproveInventory: Sendable {
    var tools: [Tool] = []
    var projects: [ProjectRow] = []
    /// The setup actually shown for each tool. If a saved choice is no longer valid, the core switches to an available
    /// setup.
    var selected: [ToolId: String] = [:]

    /// Takes tens of milliseconds and should run off the main thread. Throws if the snapshot's authorization has
    /// expired.
    static func read(_ snapshot: Snapshot, shown: [ShownSetup]) throws -> Self {
        guard let report = snapshot.windowReport() else { throw LayerglassError.NotScanned }
        let view = snapshot.setupView(shown: shown)
        return Self(
            tools: report.tools, projects: view.projects.filter { !$0.preview },
            selected: Dictionary(view.scopes.map { ($0.tool, $0.setup) }, uniquingKeysWith: { first, _ in first }))
    }
}

/// The state of Improve in one window.
@MainActor @Observable
final class ImproveModel: ConfigurationWatching {
    typealias Place = ImprovePlace

    /// The current stage of the read.
    enum Phase: Equatable {
        case loading
        case ready
        case failed(String)
    }

    private(set) var phase = Phase.loading
    /// Prevents late results from being written back after the module stops.
    private(set) var retired = false
    /// Tools, projects, and their setups.
    private(set) var inventory = ImproveInventory()
    /// The setup to display for each tool. Tools without an explicit choice show the first setup.
    private(set) var shown: [ShownSetup]
    /// The clients used to open the core. When they match the configuration module's clients, the two modules share a
    /// single scan.
    let clients: [ToolId: String]
    /// Whether the sidebar group is expanded.
    var expanded = true
    /// This window's browsing history, reused when the module restarts.
    let visits: ImproveVisits
    /// Back and forward history. Once the module stops, the next run owns the history and this run leaves it unchanged.
    private(set) var history: VisitHistory<Place> {
        get { visits.history }
        set { if !retired { visits.history = newValue } }
    }
    /// Sessions in the current scope.
    let listing = SessionListing()
    let reviews: WindowReviews
    /// The open session, or `nil` while viewing the list.
    private(set) var session: OpenedSession?
    /// Whether the toolbar's project picker popover is open. The page ignores keystrokes while it's open.
    var choosingScope = false
    /// Whether the user requested a search. Clears once the page's text field gains focus.
    private(set) var finding: Bool {
        get { session?.finding ?? listing.finding }
        set {
            if let session { session.finding = newValue } else { listing.finding = newValue }
        }
    }

    /// Asks the module to save the user's new tool or folder selection.
    @ObservationIgnored var selectionChanged: (() -> Void)?
    /// A project under temporary inspection isn't in this module's inventory, so the configuration module supplies its
    /// name.
    @ObservationIgnored private var visitingProject: (id: String, name: String)?
    let changes = Changes()
    @ObservationIgnored let opened = OpenedCore()
    @ObservationIgnored private(set) var snapshot: Snapshot?
    /// The read in progress. The next read queues behind it.
    @ObservationIgnored private(set) var reading: Task<Void, Never>?

    /// Initializes without reading from disk.
    init(visits: ImproveVisits, shown: [ShownSetup], clients: [ToolId: String], reviews: ReviewCenter) {
        self.reviews = WindowReviews(center: reviews, visits: visits)
        self.visits = visits
        self.shown = shown
        self.clients = clients
        visits.didReturn = { [weak self] in self?.selectReturned() }
    }

    /// The current place.
    var place: Place { history.current }
    /// Counts changes of place so the page knows when to scroll even if only the target suggestion changes.
    private(set) var arrivals = 0

    /// The tools available for selection, either those used in the project or those found on this Mac.
    var tools: [ToolId] {
        if let project = place.project, let row = inventory.projects.first(where: { $0.id == project }) {
            return row.tools.map(\.tool)
        }
        return inventory.tools.filter(\.status.available).map(\.id)
    }

    /// The current project's name, or `nil` when viewing the whole Mac.
    var projectTitle: String? {
        guard let id = place.project else { return nil }
        if let row = inventory.projects.first(where: { $0.id == id }) {
            return row.title(repeated: inventory.projects.count { $0.name == row.name } > 1)
        }
        return visitingProject?.id == id ? visitingProject?.name : String(localized: "Project")
    }

    /// Excludes suggestions for setups no longer on this Mac from lists and counts because they can't be opened. Counts
    /// everything until the inventory loads.
    func reachable(_ counts: [PendingCount]) -> [PendingCount] {
        guard phase == .ready else { return counts }
        return inventory.tools.flatMap { tool in
            tool.setups.compactMap { setup in counts.first { $0.tool == tool.id && $0.setup == setup.id } }
        }
    }

    /// The current tool and its displayed setup.
    var setup: (tool: Tool, setup: Setup)? {
        guard let tool = inventory.tools.first(where: { $0.id == place.tool }), let id = inventory.selected[tool.id],
            let setup = tool.setups.first(where: { $0.id == id })
        else { return nil }
        return (tool, setup)
    }

    /// Shows the session title when a session is open. Other page titles match the sidebar.
    var windowTitle: String {
        if let summary = session?.summary, !summary.title.isEmpty { return summary.name }
        return place.page.title
    }

    /// The scope to pass to the next module.
    var scopeSelection: WindowScope.Selection? {
        place.tool.map {
            .init(tool: $0, project: place.project, projectName: projectTitle, shown: shown, clients: clients)
        }
    }
}

// MARK: - Reading

extension ImproveModel {
    /// Opens the core and performs the first read in the background. Reuses the configuration module's result if it
    /// already performed the same read.
    func start(after cleanup: Task<Void, Never>?) {
        guard !UnitTestHost.active, !retired else { return }
        reviews.center.start()
        let (opened, clients) = (opened, clients)
        let work = Task.detached(priority: .userInitiated) {
            await cleanup?.value
            return await withFileWatcherPriority {
                Result {
                    let core = try opened.open { try Core(volumes: mountedVolumesForApp(), clients: clients) }
                    return try core.scanReporting(progress: NoProgress())
                }
            }
        }
        reading = Task {
            do {
                let snapshot = try await work.value.get()
                let inventory = try await currentInventory { shown in
                    try await Task.detached(priority: .userInitiated) {
                        try ImproveInventory.read(snapshot, shown: shown)
                    }.value
                }
                guard !retired else { return }
                install(snapshot, inventory)
                await watch()
            } catch {
                if !retired { phase = .failed(errorSentence(error)) }
            }
        }
    }

    /// Allows folder changes during the initial scan and inventory calculation. Accepts only the inventory for the
    /// latest selection.
    func currentInventory(_ read: @MainActor ([ShownSetup]) async throws -> ImproveInventory) async throws -> ImproveInventory {
        while !retired {
            let wanted = shown
            let result = try await read(wanted)
            if shown == wanted { return result }
        }
        throw CancellationError()
    }

    /// Installs the new snapshot and inventory, then updates the page for the current place.
    func install(_ snapshot: Snapshot, _ inventory: ImproveInventory) {
        phase = .ready
        self.snapshot = snapshot
        apply(inventory)
        showPlace()
    }

    /// Fills in missing configuration folders for saved places. A target in a folder that no longer exists can't be
    /// reused.
    func apply(_ inventory: ImproveInventory) {
        self.inventory = inventory
        let setups = Dictionary(
            inventory.tools.map { ($0.id, Set($0.setups.map(\.id))) }, uniquingKeysWith: { first, _ in first })
        history.updateAll { position in
            guard let tool = position.tool else { return }
            if let setup = position.setup, setups[tool]?.contains(setup) != true { position.forgetSetup() }
            if position.setup == nil { position.setup = inventory.selected[tool] }
        }
        if place.tool.map({ tools.contains($0) }) != true {
            history.current.forgetSetup()
            history.current.tool = tools.first
            history.current.setup = tools.first.flatMap { inventory.selected[$0] }
        }
        // Tools without a folder selection show the first setup. If a new setup appears before the current one, keep
        // showing the current setup.
        guard let tool = place.tool, let setup = place.setup, inventory.selected[tool] != setup else { return }
        if shown.contains(where: { $0.tool == tool && $0.setup == setup }) {
            history.current.forgetSetup()
            history.current.setup = inventory.selected[tool]
        } else {
            use(setup, for: tool)
        }
    }

    /// Uses the latest report after the core has read the configuration again.
    func refresh() {
        guard phase == .ready, let core = opened.core, !retired else { return }
        let (previous, shown) = (reading, shown)
        reading = Task {
            await previous?.value
            let latest = await Task.detached(priority: .userInitiated) {
                try? { () throws -> (Snapshot, ImproveInventory) in
                    let snapshot = try core.update(shown: shown).snapshot
                    return (snapshot, try ImproveInventory.read(snapshot, shown: shown))
                }()
            }.value
            guard !retired, let latest, shown == self.shown else { return }
            install(latest.0, latest.1)
        }
    }

    /// Rechecks the configuration, list, and open session when the app returns to the foreground.
    func lookAgain() {
        guard phase == .ready, let core = opened.core else { return }
        Task.detached(priority: .utility) { core.lookAgain() }
        reviews.refresh()
        listing.reload()
        session?.reload()
    }

    /// Cuts off all access and releases system watchers in the background.
    func retire(after previous: Task<Void, Never>?) -> Task<Void, Never> {
        retired = true
        reviews.show(nil)
        selectionChanged = nil
        let core = opened.retire()
        core?.retire()
        listing.close()
        session?.close()
        session = nil
        snapshot = nil
        return Task.detached(priority: .utility) { [reading] in
            core?.finishWatching()
            await previous?.value
            await reading?.value
        }
    }
}

// MARK: - Navigation

extension ImproveModel {
    /// Switches projects or shows the whole Mac for `nil`. If the project hasn't used the current tool, switches to the
    /// first tool it has used.
    func openProject(_ row: ProjectRow?) {
        var tool = place.tool
        if let row, !row.tools.contains(where: { $0.tool == tool }) { tool = row.tools.first?.tool }
        go(to: Place(tool: tool, project: row?.id, page: place.page))
    }

    /// Switches tools within the same project.
    func openTool(_ tool: ToolId) { go(to: Place(tool: tool, project: place.project, page: place.page)) }

    /// Opens a session and optionally selects the group containing a particular message.
    func open(_ session: String, turn: UInt32? = nil) {
        go(to: Place(tool: place.tool, project: place.project, session: session, turn: turn))
    }

    /// Opens a page from the sidebar or a related suggestion.
    func show(_ page: ImproveSection, suggestion: String? = nil) {
        go(to: Place(tool: place.tool, project: place.project, page: page, suggestion: suggestion))
    }

    /// Opens a suggestion raised again because the issue recurred. Switches to its project if it's outside the current
    /// scope.
    func show(_ raised: FollowUpSuggestion) {
        var project = place.project
        if reviews.state?.suggestions.contains(where: { $0.id == raised.id }) != true {
            project = raised.project?.id
            if let raised = raised.project { visitingProject = (raised.id, raised.name) }
        }
        go(to: Place(tool: place.tool, project: project, page: raised.open ? .suggestions : .results, suggestion: raised.id))
    }

    /// Opens all suggestions for another tool or setup across projects.
    func openSuggestions(of tool: ToolId, setup: String) {
        go(to: Place(tool: tool, setup: setup, page: .suggestions))
    }

    /// Expands one suggestion or collapses them all for `nil`. Updates the current place without adding a history
    /// entry.
    func expand(_ suggestion: String?) {
        if suggestion != place.suggestion { look { $0.discussion = nil } }
        history.current.suggestion = suggestion
    }

    /// Changes the current page's appearance without adding a history entry.
    func look(_ change: (inout ImproveLook) -> Void) {
        var look = place.look
        change(&look)
        if look != place.look { history.current.look = look }
    }

    /// Moves forward or back by `step` entries.
    func move(by step: Int) {
        let previous = place
        history.move(by: step)
        if previous.session == place.session, previous.turn != place.turn, let turn = place.turn { session?.jump(to: turn) }
        arrive(from: previous)
    }

    /// Searches the open session or returns to the list to filter by title if no session is open. Closes the detail
    /// view first if it covers the search field.
    func find() {
        if let session {
            if session.filled || session.squeezed { session.panel = nil }
            session.section = .timeline
        } else {
            show(.sessions)
        }
        finding = true
    }

    /// Runs once when the field appears or a request arrives. Returns whether the field should take focus.
    func takeFind() -> Bool {
        defer { finding = false }
        return finding
    }

    /// Search is unavailable when there are no sessions.
    var canFind: Bool {
        guard phase == .ready else { return false }
        if let session { return session.detail != nil }
        return listing.state == .ready && !listing.rows.isEmpty
    }

    /// Switches to another setup for the same tool and keeps the current page and project.
    func show(_ setup: String) {
        go(to: Place(tool: place.tool, setup: setup, project: place.project, page: place.page))
    }

    /// Uses this setup for `tool` from now on. The project list updates afterward.
    private func use(_ setup: String, for tool: ToolId) {
        shown.removeAll { $0.tool == tool }
        shown.append(ShownSetup(tool: tool, setup: setup))
        inventory.selected[tool] = setup
        refresh()
    }

    /// Adopts the scope left by another module. Changes nothing if the scopes already match.
    func adopt(_ wanted: WindowScope.Selection) {
        if let id = wanted.project, let name = wanted.projectName { visitingProject = (id, name) }
        var moved = false
        if wanted.shown != shown {
            let old = shown
            shown = wanted.shown
            // Other tools and previous folders stay in history so Back can still return to them.
            for tool in Set((old + shown).map(\.tool)) {
                let next = shown.first { $0.tool == tool }?.setup
                guard next != old.first(where: { $0.tool == tool })?.setup, next == nil || next != inventory.selected[tool] else {
                    continue
                }
                // The new inventory hasn't loaded yet. Record the target setup now so history remembers it.
                inventory.selected[tool] = next ?? inventory.tools.first { $0.id == tool }?.setups.first?.id
                if tool == wanted.tool { moved = true }
            }
            refresh()
        }
        if moved || wanted.tool != place.tool || wanted.project != place.project {
            go(to: Place(tool: wanted.tool, project: wanted.project, page: place.page))
        }
    }

    /// Adds a history entry and displays it. If already there, removes only handled cards without duplicating the
    /// entry. Defaults to the tool's displayed setup when no folder is specified.
    func go(to next: Place) {
        var next = next
        if next.setup == nil { next.setup = next.tool.flatMap { inventory.selected[$0] } }
        guard !place.leads(to: next) else { return look { $0.settle() } }
        if place.session == next.session, let turn = next.turn { session?.jump(to: turn) }
        let previous = place
        history.append(next)
        arrive(from: previous)
    }

    /// Switches to the folder at the new place before updating the page. On a page change, expands the sidebar group to
    /// reveal the selected row.
    private func arrive(from previous: Place) {
        arrivals += 1
        if previous.page != place.page { expanded = true }
        if let tool = place.tool, let setup = place.setup, inventory.selected[tool] != setup { use(setup, for: tool) }
        showPlace()
        selectionChanged?()
    }

    /// Updates the list and open session for the current place.
    private func showPlace() {
        guard !retired, let snapshot else { return }
        guard let (tool, setup) = setup else {
            reviews.show(nil)
            listing.close()
            session?.close()
            session = nil
            return
        }
        let scope = ReviewPlace(tool: tool.id, setup: setup.id, project: place.project)
        reviews.show(scope)
        let changed = listing.source != scope
        let renewed = listing.show(scope, from: snapshot)
        selectReturned()
        if !changed, let session, session.id == place.session {
            if renewed { session.reload(reopen: true) }
            return
        }
        session?.close()
        session = place.session.map { OpenedSession(id: $0, in: listing, turn: place.turn) }
    }
}

extension ImproveModel {
    /// Reselects the sessions from a canceled review.
    private func selectReturned() {
        guard !retired, let place = listing.source else { return }
        let sessions = visits.takeReturned(in: place)
        if !sessions.isEmpty { listing.restore(sessions) }
    }
}

/// Nothing can appear before the list is ready, so no scan progress is needed.
private final class NoProgress: ScanProgress {
    func foundTools(tools: [ToolHeading]) {}
}

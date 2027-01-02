// The window keeps one bounded history. Each visit records the tool, kind, and detail IDs without retaining old
// reports.
import Foundation

/// A location the current window can return to.
struct Location: Equatable, Sendable {
    /// Keeps a visit tied to its original detail view when other history entries are removed. Revisiting the same page
    /// creates a separate return location.
    let visitID = UUID()
    /// A local tool or working directory.
    var page: Page
    var tool: ToolId?
    /// Uses the page default when no kind is selected.
    var tab: KindTab?
    /// Looks up IDs in the current snapshot again when returning to details.
    var panel = PanelState()

    /// The sidebar, content, and scroll targets share this selection rule. When no kind is specified, only the tool
    /// configuration page defaults to the first kind.
    func selection(in kinds: [Kind]) -> KindTab {
        if page == .overview { return .summary }
        if let tab {
            if case .kind(let id) = tab, !kinds.contains(where: { $0.id == id }) { return .summary }
            return tab
        }
        if case .tool = page, let first = kinds.first { return .kind(first.id) }
        return .summary
    }
}

/// Scope and kind changes share back and forward history. Navigating to a new location discards forward history.
struct Navigation: Equatable, Sendable {
    /// A fixed capacity keeps pages from accumulating indefinitely during long sessions.
    private static let capacity = 100
    /// Starts with Overview for This Mac on first open.
    private var visits = VisitHistory(Location(page: .overview), capacity: capacity)
    var history: [Page] { visits.visited.map(\.page) }
    /// All reachable scopes, including those in forward history.
    var pages: Set<Page> { Set(visits.entries.map(\.page)) }
    var location: Location { visits.current }
    var current: Page { location.page }
    var canGoBack: Bool { visits.canGoBack }
    var canGoForward: Bool { visits.canGoForward }

    /// Uses only visits the user can go back to when choosing a project's tool. Forward history and evicted projects
    /// don't influence new selections.
    func lastTool(for project: String) -> ToolId? {
        visits.visited.last { $0.page == .project(project) && $0.tool != nil }?.tool
    }

    /// Keeps directory resource references out of cross-page history because they're tied to the original snapshot.
    mutating func remember(_ panel: PanelState) {
        if panel.entries.contains(where: { if case .resource = $0 { true } else { false } }) {
            visits.current.panel = PanelState()
        } else {
            visits.current.panel = panel
        }
    }

    /// Keeps only navigation locations after configuration directory changes so items and files from the old directory
    /// can't be restored. Automatic fallback clears details only for affected tools and old records whose tool can't be
    /// identified.
    mutating func clearDetails(for changed: Set<ToolId>? = nil) {
        visits.updateAll { visit in
            if let changed, let tool = visit.tool, !changed.contains(tool) { return }
            visit.panel = PanelState()
        }
    }

    /// Checks only visits within the history limit. If the project remains but its tool disappears, returns to the
    /// project overview based on current registrations without writing a tool preference for the user.
    mutating func reconcileProjects(in data: SidebarData) {
        visits.updateAll { visit in
            guard case .project(let id) = visit.page, let tool = visit.tool,
                let row = data.project(id), !row.tools.contains(where: { $0.tool == tool })
            else { return }
            visit = Location(page: visit.page)
        }
    }

    /// Replaces unsupported kinds with Overview for This Mac. A tool switch before the report arrives keeps the
    /// previous kind until support can be checked. `kinds` supplies the tool's local kinds or `nil` if there's no
    /// usable configuration, leaving the page to explain what wasn't found.
    mutating func reconcileKinds(_ kinds: (ToolId) -> [Kind]?) {
        visits.updateAll { visit in
            guard case .tool(let tool) = visit.page, case .kind(let id) = visit.tab,
                let known = kinds(tool), !known.contains(where: { $0.id == id })
            else { return }
            visit = Location(page: .overview, tool: tool)
        }
    }

    /// Remembers the actual tool before leaving a scope so later preference changes don't affect the return visit.
    mutating func rememberTool(_ tool: ToolId) {
        if location.tool == nil { visits.current.tool = tool }
    }

    /// Preserves forward history when the user clicks the current item again.
    mutating func go(to page: Page, tool: ToolId? = nil, tab: KindTab? = nil) {
        let selected: ToolId? = if case .tool(let id) = page { id } else { tool }
        guard page != current || selected != location.tool || tab != location.tab else { return }
        visits.append(Location(page: page, tool: selected, tab: tab))
    }

    /// Moves back or forward one visit.
    mutating func move(by step: Int) {
        visits.move(by: step)
    }

    /// Removes an invalid project and returns to the most recent remaining scope when possible.
    mutating func close(_ page: Page) {
        visits.removeAll(where: { $0.page == page }, fallback: Location(page: .overview))
    }
}

/// The toolbar and sidebar track only the scope, tool, and history buttons without subscribing to individual visits or
/// details.
struct WindowNavigation: Equatable, Sendable {
    /// A nil value means This Mac. Projects store only their registered ID.
    let project: String?
    /// For This Mac, the current snapshot and user preferences determine the tool if unspecified. Projects choose
    /// separately from their available tools.
    let tool: ToolId?
    /// Whether history contains a location to go back to.
    let back: Bool
    /// Whether history contains a location to go forward to.
    let forward: Bool

    /// Keeps the toolbar selection unchanged when moving from Overview to a kind in the same tool.
    init(_ navigation: Navigation) {
        switch navigation.current {
        case .project(let id):
            project = id
            tool = nil
        case .tool(let id):
            project = nil
            tool = id
        case .overview:
            project = nil
            tool = navigation.location.tool
        }
        back = navigation.canGoBack
        forward = navigation.canGoForward
    }
}

/// The location the user left in Configuration, retained while another module is visible.
struct LeftPlace {
    var navigation: Navigation
    let tool: ToolId?
    let project: String?
}

extension ConfigurationModel {
    /// Keeps the project when switching kinds. Only Overview for This Mac has a separate page.
    func choose(_ tab: KindTab, of tool: ToolId) {
        if case .project(let id) = navigation.current {
            visit(.project(id), tool: tool, tab: tab)
        } else if tab == .summary {
            visit(.overview, tool: tool)
        } else {
            visit(.tool(tool), tool: tool, tab: tab)
        }
    }

    /// Search and Sharing follow the same source navigation rules. Only specific configuration items belong to a kind.
    /// Standalone files open in Source files.
    func visitSource(tool: ToolId, project: String?, kind: KindId?) {
        let tab = kind.map(KindTab.kind) ?? .allFiles
        guard let project else {
            visit(.tool(tool), tab: tab)
            return
        }
        visit(.project(project), tool: tool, tab: tab)
    }

    /// Switches tools within the same scope.
    func changeTool(to target: ToolId) {
        guard target != currentTool else { return }
        enter(projectID, tool: target)
    }

    /// Keeps the corresponding kind after a scope or tool change and falls back to Overview if it's missing. Project
    /// data loads only after the switch, so the corresponding kind stays selected initially.
    func enter(_ project: String?, tool target: ToolId) {
        let tab = target == currentTool ? shownTab : shownTab.forTool(target)
        if let project {
            visit(.project(project), tool: target, tab: tab)
            return
        }
        let missing =
            if case .kind(let id) = tab, let setup = tool(target).flatMap(pageSetup(of:)) {
                !setup.kinds.contains { $0.id == id }
            } else { tab == .summary }
        if missing { visit(.overview, tool: target) } else { visit(.tool(target), tool: target, tab: tab) }
    }

    /// The kind actually displayed on the page. Until the data arrives, the requested kind is the one to show next.
    private var shownTab: KindTab {
        let known = projectID.map { projectData(for: $0) != nil } ?? (currentTool.flatMap(tool).flatMap(pageSetup(of:)) != nil)
        if !known, let requested = navigation.location.tab { return requested }
        return navigation.location.selection(in: visibleKinds)
    }

    /// Saves details for the previous page and resolves them again against the snapshot on forward navigation.
    func visit(_ page: Page, tool: ToolId? = nil, tab: KindTab? = nil) {
        // Publish the previous page and destination together so an intermediate state can't change the preferred tool
        // or clear unsaved details. If the scope changes while another module is visible, start from the location the
        // user left.
        var next = left?.navigation ?? remembered
        next.go(to: page, tool: tool, tab: tab)
        navigation = next
    }

    /// The current history with the displayed tool and open details recorded for the current visit.
    var remembered: Navigation {
        var now = navigation
        if let currentTool { now.rememberTool(currentTool) }
        now.remember(panel)
        return now
    }

    /// The keyboard and toolbar share one history.
    func move(by step: Int) {
        guard (step == -1 && navigation.canGoBack) || (step == 1 && navigation.canGoForward) else { return }
        var next = remembered
        next.move(by: step)
        navigation = next
    }

    /// The current tool's kinds. While project data is being computed, global kinds stay out of the project page.
    var visibleKinds: [Kind] {
        if let id = projectID { return projectData(for: id)?.kinds ?? [] }
        return currentTool.flatMap(tool).flatMap(pageSetup(of:))?.kinds ?? []
    }
}

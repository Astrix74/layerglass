// Uses a native host to press the real "Fill the window" button. Checks Reduce Motion, repeated toggles, and what
// happens when the window actually shrinks. Reads no configuration.

import AppKit
import Observation
import SwiftUI
import Testing

@testable import Layerglass

/// Provides Overview and Source files without starting a scan or file watch.
private final class WorkspaceSnapshot: Snapshot, @unchecked Sendable {
    override func setupView(shown: [ShownSetup]) -> SetupView {
        let extra = ToolInstallation(
            clients: [], name: "OpenCode", installed: false, version: nil, hasConfiguration: true,
            projectConfiguration: false, restricted: false, channel: nil)
        return SetupView(
            installations: [extra], preview: nil,
            scopes: [SetupDiagnostics(facts: emptyFacts, tool: .claudeCode, setup: "test", diagnostics: [])], projects: [],
            relations: ScopeRelations(usedBy: [], shared: [], sources: []))
    }
    override func windowReport() -> Report {
        let setup = Setup(
            id: "test", how: .default, home: "~/.claude", global: "~/.claude.json",
            provider: nil, providerIssue: .noRecord, login: .missing, kinds: [], files: [], projects: [])
        let tool = Tool(id: .claudeCode, version: nil, status: .installed, setups: [setup])
        let extra = Tool(id: ToolId(code: 3), version: nil, status: .configurationOnly, setups: [])
        return Report(registeredFolders: [], tools: [tool, extra], files: [], folderLinks: [])
    }
}

@MainActor
struct PanelHostingTests {
    @Test func titleOnlyFollowsVerticalScrollingPastItsMidpoint() {
        #expect(!ScrolledTitle.passedTop(CGRect(x: 900, y: 20, width: 250, height: 24)))
        #expect(!ScrolledTitle.passedTop(CGRect(x: 0, y: -20, width: 0, height: 0)))
        #expect(!ScrolledTitle.passedTop(CGRect(x: 0, y: -12, width: 250, height: 24)))
        #expect(ScrolledTitle.passedTop(CGRect(x: 0, y: -13, width: 250, height: 24)))
    }

    /// Hosts SwiftUI in a real window and prevents AppKit from releasing an object Swift still manages when the window
    /// closes.
    private func window(_ content: some View) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 50, y: 50, width: 1000, height: 600),
            styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: content)
        window.makeKeyAndOrderFront(nil)
        // SwiftUI creates virtual buttons after the first accessibility query. Query only the test host's own windows.
        let app = AXUIElementCreateApplication(getpid())
        var windows: CFTypeRef?
        let status = AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &windows)
        #expect(status == .success)
        return window
    }

    /// A module independent of Configuration uses the same window shell to open the detail view and navigate back and
    /// forward without a configuration model, tool, or snapshot.
    @Test func anIndependentModuleRunsInTheSameWindow() async throws {
        let module = ReadingModule(id: "reading")
        let state = WindowState(modules: [module])
        state.reconcile()
        let session = try #require(module.session)
        let host = window(WindowView(presentSearch: { _ in }) { EmptyView() }.environment(state))
        defer { host.close() }
        session.history.append(.article)
        try await settle(host) { session.visibleArticle == "Article" }
        session.history.move(by: -1)
        try await settle(host) { session.visibleArticle == nil }
        session.history.move(by: 1)
        try await settle(host) { session.visibleArticle == "Article" }
    }

    /// The test window displays only one scrollable area.
    private func scrollView(in view: NSView) -> NSScrollView? {
        if let scroll = view as? NSScrollView { return scroll }
        for child in view.subviews {
            if let found = scrollView(in: child) { return found }
        }
        return nil
    }

    /// Closing the detail view immediately discards the item's content. Reopening reuses the empty viewport so system
    /// observers don't accumulate.
    @Test func reopeningDetailsReusesViewportAndDropsOldContent() async throws {
        let model = ConfigurationModel()
        model.openItem("first")
        let host = window(ConfigurationArea(room: 1000) { Color.clear }.environment(model))
        defer { host.close() }
        let root = try #require(host.contentView)
        try await settle(host) { scrollView(in: root) != nil && buttons(in: root).count == 2 }
        let original = try #require(scrollView(in: root))
        model.panel.close()
        try await settle(host) { buttons(in: root).isEmpty }
        try await Task.sleep(for: .milliseconds(300))
        model.openItem("second")
        try await settle(host) { buttons(in: root).count == 2 }
        #expect(scrollView(in: root) === original)
    }

    /// Restoration remembers only the selection. No additional tools are available to browse until a new snapshot
    /// arrives.
    @Test func restorationRechecksTheLocalToolBeforeShowingIt() async throws {
        let window = ConfigurationWindow()
        window.settings.restore(WindowModuleTests.settings())
        let first = try #require(window.model)
        await first.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        first.changeTool(to: ToolId(code: 3))
        window.state.suspend()
        window.state.resume()
        window.state.suspend()
        window.state.resume()
        let next = try #require(window.model)
        #expect(next.selectableTools.isEmpty)
        await next.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        #expect(next.currentTool?.name == "OpenCode")
    }

    /// Repeated pauses and resumes must release old snapshots promptly and rebuild a usable configuration view.
    @Test func resumingRestoresTheWorkspaceWithoutReusingAnAuthorization() async throws {
        let workspace = ConfigurationWindow()
        workspace.settings.restore(WindowModuleTests.settings())
        workspace.state.sidebarVisible = false
        let first = try #require(workspace.model)
        await first.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        first.phase = .ready
        let host = window(WindowView(presentSearch: { _ in }) { EmptyView() }.environment(workspace.state))
        defer { host.close() }
        let root = try #require(host.contentView)
        try await settle(host) { scrollView(in: root) != nil }
        for _ in 0..<3 {
            let previous = try #require(workspace.model)
            workspace.state.suspend()
            try await Task.sleep(for: .milliseconds(150))
            root.layoutSubtreeIfNeeded()
            #expect(previous.retired && previous.snapshot == nil)
            workspace.state.resume()
            let next = try #require(workspace.model)
            #expect(next !== previous && next.snapshot == nil)
            await next.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
            next.phase = .ready
            try await Task.sleep(for: .milliseconds(150))
            root.layoutSubtreeIfNeeded()
            try await settle(host) { scrollView(in: root) != nil }
        }
    }

    /// Rebuilding the scroll container repeatedly causes AppKit observers to accumulate. Checks the actual control's
    /// identity to avoid relying on private system class names.
    @Test func overviewAndCategoriesShareTheNativeScrollView() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        let host = window(ConfigurationContent().environment(model))
        defer { host.close() }

        let root = try #require(host.contentView)
        root.layoutSubtreeIfNeeded()
        let original = try #require(scrollView(in: root))
        for page in [Page.tool(.claudeCode), .overview] {
            model.visit(page, tab: page == .overview ? nil : .allFiles)
            try await Task.sleep(for: .milliseconds(300))
            root.layoutSubtreeIfNeeded()
            #expect(model.navigation.current == page)
            #expect(scrollView(in: root) === original)
        }
    }

    /// A new report for the same scope preserves the reading position. Switching to another kind returns to the top.
    @Test func refreshPreservesReadingPositionAndNavigationReturnsToTop() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        let host = window(
            WorkspaceScroll {
                Text(verbatim: "Version \(model.reportVersion)").frame(height: 2400)
            }.environment(model))
        defer { host.close() }
        let root = try #require(host.contentView)
        try await settle(host) { scrollView(in: root)?.documentView != nil }
        let viewport = try #require(scrollView(in: root))
        let document = try #require(viewport.documentView)
        try await settle(host) { document.bounds.height > 2200 }
        document.scroll(NSPoint(x: 0, y: 600))
        try await settle(host) { viewport.documentVisibleRect.minY > 500 }
        // Wait for both the system scroll geometry and SwiftUI preference values before simulating an external refresh.
        try await Task.sleep(for: .milliseconds(120))
        await model.replaceSnapshot(WorkspaceSnapshot(noHandle: .init()))
        try await Task.sleep(for: .milliseconds(120))
        #expect(viewport.documentVisibleRect.minY > 500)
        model.choose(.allFiles, of: .claudeCode)
        try await settle(host) { viewport.documentVisibleRect.minY < 1 }
        #expect(scrollView(in: root) === viewport)
    }

    /// The error message takes just one line. Its scroll position must never replace the user's position when leaving
    /// the timeline.
    @Test func sessionRecoveryRestoresTheTimelineScrollPosition() async throws {
        try #require(UnitTestHost.active)
        let fixture = SessionFixture(noHandle: .init())
        fixture.list.session.turns.withLock { $0 = (0..<80).map { SessionFixture.turn($0) } }
        let listing = SessionListing()
        listing.show(ReviewPlace(tool: .codex, setup: "one", project: nil), from: fixture)
        let session = OpenedSession(id: "a", in: listing)
        defer { session.close() }
        await session.reading?.value
        let model = ImproveModel(visits: ImproveVisits(tool: .codex), shown: [], clients: [:], reviews: ReviewCenter())
        let host = window(SessionPage(session: session, width: 1000).environment(model))
        defer { host.close() }
        let root = try #require(host.contentView)
        try await settle(host) { (scrollView(in: root)?.documentView?.bounds.height ?? 0) > 2000 }
        let viewport = try #require(scrollView(in: root))
        viewport.documentView?.scroll(NSPoint(x: 0, y: 600))
        try await settle(host) { viewport.documentVisibleRect.minY > 500 }
        try await Task.sleep(for: .milliseconds(120))
        let before = viewport.documentVisibleRect.minY
        for busy in [true, true, false] {
            fixture.fails.withLock { $0 = busy }
            fixture.list.session.busy.withLock { $0 = busy }
            listing.reload()
            session.reload()
            await session.reading?.value
            await listing.loading?.value
            if busy { try await settle(host) { viewport.documentVisibleRect.minY < 1 } }
        }
        try await settle(host) { abs(viewport.documentVisibleRect.minY - before) < 1 }
    }

    /// Uses the public accessibility tree to check actual control roles and cover button styles for which SwiftUI
    /// creates no separate `NSButton`.
    private func buttons(in item: Any) -> [AnyObject] {
        // SwiftUI's virtual nodes respond to AppKit's public accessibility methods even when they don't declare
        // conformance to the full protocol.
        let element = item as AnyObject
        if element.accessibilityRole?() == .button { return [element] }
        return (element.accessibilityChildren?() ?? []).flatMap { buttons(in: $0) }
    }

    /// Triggers the real button through the system Press action. The test must never toggle the fill state directly.
    private func pressFill(in window: NSWindow) throws {
        let root = try #require(window.contentView)
        let controls = buttons(in: root)
        try #require(controls.count == 2)
        let fill = try #require(controls.first { $0.accessibilityIdentifier?() == "panel:fill" })
        let close = try #require(controls.first { $0.accessibilityIdentifier?() == "panel:close" })
        let fillFrame = try #require(fill.accessibilityFrame?())
        let closeFrame = try #require(close.accessibilityFrame?())
        #expect(!fillFrame.isEmpty && !closeFrame.isEmpty)
        #expect(fillFrame.minX < closeFrame.minX)
        let pressed = fill.accessibilityPerformPress?()
        #expect(pressed == true)
    }

    /// Waits up to two seconds for SwiftUI layout and animation callbacks.
    private func settle(_ window: NSWindow, until condition: () -> Bool) async throws {
        for _ in 0..<100 {
            window.contentView?.layoutSubtreeIfNeeded()
            window.displayIfNeeded()
            if condition() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(condition())
    }

    @Test func reducedMotionFillsImmediatelyAndARealWindowCanShrinkAndRecover() async throws {
        try #require(UnitTestHost.active)
        let state = HostedPanelState()
        state.model.panel.open(.item("fixture"), after: false)
        let panel = window(HostedPanel(state: state, reduceMotion: true))
        defer { panel.close() }
        try await settle(panel) { buttons(in: panel.contentView!).count == 2 }
        try pressFill(in: panel)
        #expect(state.model.panel.filled)
        #expect(!state.motion.widening)
        try await settle(panel) { panel.contentView!.intrinsicContentSize.width > 990 }
        try pressFill(in: panel)
        #expect(!state.model.panel.filled)
        #expect(!state.motion.widening)
        try await settle(panel) { abs(panel.contentView!.intrinsicContentSize.width - 400) < 1 }

        let main = window(
            GeometryReader { geometry in
                ConfigurationArea(room: geometry.size.width) { Text("Fixture page").frame(maxWidth: .infinity, maxHeight: .infinity) }
            }.environment(state.model))
        defer { main.close() }
        try await settle(main) { !state.model.panelSqueezed }
        main.setContentSize(NSSize(width: 640, height: 600))
        try await settle(main) { state.model.panelSqueezed && buttons(in: main.contentView!).count == 1 }
        main.setContentSize(NSSize(width: 1000, height: 600))
        try await settle(main) { !state.model.panelSqueezed && buttons(in: main.contentView!).count == 2 }
    }

    @Test func theSessionPanelAlsoFillsWithoutMovementWhenMotionIsReduced() async throws {
        try #require(UnitTestHost.active)
        let session = OpenedSession(id: "fixture", in: SessionListing())
        defer { session.close() }
        await session.reading?.value
        let motion = DetailMotion()
        let layout = DetailLayout(fullWidth: 1000, motion: motion, draggingWidth: nil, reduceMotion: true)
        let model = ImproveModel(visits: ImproveVisits(tool: .codex), shown: [], clients: [:], reviews: ReviewCenter())
        let panel = window(SessionPanel(session: session, layout: layout).environment(model))
        defer { panel.close() }
        try await settle(panel) { buttons(in: panel.contentView!).count == 2 }
        for filled in [true, false] {
            try pressFill(in: panel)
            #expect(session.filled == filled && !motion.widening)
        }
    }

    @Test func rapidFillRestoreAndFillSettlesAtTheFinalOuterWidth() async throws {
        try #require(UnitTestHost.active)
        let state = HostedPanelState()
        state.model.panel.open(.item("fixture"), after: false)
        let panel = window(HostedPanel(state: state, reduceMotion: false))
        defer { panel.close() }
        try await settle(panel) { buttons(in: panel.contentView!).count == 2 }
        for filled in [true, false, true] {
            try pressFill(in: panel)
            #expect(state.model.panel.filled == filled)
            #expect(state.motion.widening)
            try await Task.sleep(for: .milliseconds(20))
        }
        try await settle(panel) {
            !state.motion.widening && state.model.panel.filled && panel.contentView!.intrinsicContentSize.width > 990
        }
        try pressFill(in: panel)
        try await settle(panel) {
            !state.motion.widening && !state.model.panel.filled && abs(panel.contentView!.intrinsicContentSize.width - 400) < 1
        }
    }
}

/// The host checks the detail width through the animation state used by the main viewport.
@MainActor @Observable private final class HostedPanelState {
    let model = ConfigurationModel()
    let motion = DetailMotion()
}

/// Keeps the production actions and internal state while the outer container uses the actual side-by-side and full
/// widths.
private struct HostedPanel: View {
    let state: HostedPanelState
    let reduceMotion: Bool

    var body: some View {
        PanelView(
            layout: DetailLayout(fullWidth: 1000, motion: state.motion, draggingWidth: nil, reduceMotion: reduceMotion)
        )
        .frame(width: state.model.panel.filled ? 1000 : 400)
        .environment(state.model)
    }
}

// Uses the preferences of the test host in memory and never touches the tools on this Mac. When access is granted, the
// tests check which windows get a configuration model.
import Testing

@testable import Layerglass

/// A window assembled like `WorkspaceWindow` without creating a system window.
@MainActor
struct ConfigurationWindow {
    let settings: WindowPreferences
    let configuration: ConfigurationModule
    let state: WindowState
    /// The active configuration browsing model.
    var model: ConfigurationModel? { configuration.model }

    /// Passing shared preferences lets windows affect one another as they would in the same app.
    init(settings: WindowPreferences = WindowPreferences()) {
        self.settings = settings
        configuration = ConfigurationModule(settings: settings, scope: WindowScope())
        state = WindowState(modules: [configuration])
        settings.register(state)
    }
}

@MainActor
struct WindowModuleTests {
    /// Display preferences independent of the development machine.
    static func settings() -> Preferences {
        Preferences(shown: [], appearance: .dark, selectedTool: .codex)
    }

    @Test func suspendingRetiresPriorInstancesAndRestoresOnlyOrdinaryNavigation() throws {
        let window = ConfigurationWindow()
        window.settings.restore(Self.settings())
        let first = try #require(window.model)
        first.choose(.health, of: .codex)
        first.panel.open(.item("selection"), after: false)
        first.searching = true
        window.state.suspend()
        #expect(first.retired && first.snapshot == nil && !first.searching && !first.panel.isOpen)
        #expect(window.model == nil)
        window.state.resume()
        let next = try #require(window.model)
        #expect(next !== first)
        #expect(next.navigation.location.tab == .health && !next.panel.isOpen)
        window.state.resume()
        #expect(window.model === next)
        window.state.suspend()
        window.state.suspend()
        #expect(next.retired && window.model == nil)
        window.state.resume()
        #expect(window.model !== next)
    }

    /// The window passes selected client IDs only to its own next scan. Other tabs and shared preferences don't inherit
    /// them.
    @Test func clientChoicesStayWithTheSuspendedWindow() throws {
        let shared = WindowPreferences()
        shared.restore(Self.settings())
        let window = ConfigurationWindow(settings: shared)
        let original = try #require(window.model)
        original.selectedClients[.codex] = "fixture-client"
        window.state.suspend()
        let other = ConfigurationWindow(settings: shared)
        let independent = try #require(other.model)
        #expect(independent.selectedClients.isEmpty)
        window.state.resume()
        let resumed = try #require(window.model)
        #expect(resumed !== original)
        #expect(resumed.selectedClients[.codex] == "fixture-client")
        #expect(shared.value == Self.settings())
        resumed.selectedClients.removeAll()
        window.state.suspend()
        window.state.resume()
        #expect(window.model?.selectedClients.isEmpty == true)
    }

    @Test func staleSidebarSelectionCannotChangeANewWindow() throws {
        let window = ConfigurationWindow()
        window.settings.restore(Self.settings())
        let model = try #require(window.model)
        let old = window.state.selection
        let health = SidebarItem(module: "configuration", page: KindTab.health)
        window.state.suspend()
        window.state.resume()
        old.wrappedValue = health
        #expect(model.retired)
        #expect(window.model?.navigation.current == .overview)
        window.state.selection.wrappedValue = health
        #expect(window.model?.navigation.location.tab == .health)
    }

    @Test func unreadablePreferencesPauseScanningUntilRetry() {
        let window = ConfigurationWindow()
        window.settings.restore(nil)
        #expect(window.settings.failed && window.model == nil)
        window.settings.restore(Self.settings())
        #expect(!window.settings.failed && window.model != nil)
    }

    /// A new window must start without the previous window's history, search, detail view, or temporary access state.
    @Test func newWorkspaceStartsAtOverviewWithoutTheFirstWindowsInteraction() throws {
        let shared = WindowPreferences()
        shared.restore(Self.settings())
        let first = ConfigurationWindow(settings: shared)
        let left = try #require(first.model)
        left.choose(.health, of: .codex)
        left.panel.open(.item("first"), after: false)
        left.searching = true
        left.searchEverywhere = true
        left.inspectingProject = true
        let second = ConfigurationWindow(settings: shared)
        let right = try #require(second.model)
        #expect(left !== right)
        #expect(right.navigation.current == .overview && !right.navigation.canGoBack)
        #expect(!right.searching && !right.searchEverywhere && !right.panel.isOpen)
        #expect(!right.inspectingProject)
        second.state.suspend()
        #expect(right.retired && !left.retired)
        #expect(first.model === left)
        #expect(left.searching && left.searchEverywhere && left.panel.isOpen)
        #expect(left.navigation.location.tab == .health)
    }

    /// Disabling the module revokes configuration access in every window. Re-enabling it leaves hidden windows
    /// suspended.
    @Test func disablingConfigurationRetiresEveryWorkspaceWithoutRevivingHiddenOnes() throws {
        let shared = WindowPreferences()
        let first = ConfigurationWindow(settings: shared)
        let second = ConfigurationWindow(settings: shared)
        let hidden = ConfigurationWindow(settings: shared)
        hidden.state.suspend()
        shared.restore(Self.settings())
        let left = try #require(first.model)
        let right = try #require(second.model)
        left.searching = true
        right.panel.open(.item("detail"), after: false)
        shared.setEnabled(false, for: "configuration")
        #expect(left.retired && !left.searching && right.retired && !right.panel.isOpen)
        #expect(first.model == nil && second.model == nil)
        #expect(!first.configuration.available && !second.configuration.available)
        let late = ConfigurationWindow(settings: shared)
        #expect(late.model == nil)
        second.settings.setAppearance(.light)
        #expect(shared.appearance == .light)
        shared.setEnabled(true, for: "configuration")
        #expect(hidden.model == nil && hidden.state.suspended)
        #expect(late.model != nil && first.model !== left && second.model !== right)
        let fresh = try #require(second.model)
        #expect(!fresh.panel.isOpen && !fresh.searching)
        hidden.state.resume()
        #expect(hidden.model != nil)
    }

    /// A cold start with Configuration disabled must allow preference loading and retries without ever starting a scan,
    /// even briefly.
    @Test func disabledConfigurationNeverStartsWhilePreferencesLoadOrRetry() {
        let shared = WindowPreferences()
        shared.setEnabled(false, for: "configuration")
        let window = ConfigurationWindow(settings: shared)
        shared.restore(nil)
        #expect(window.settings.failed && window.model == nil)
        shared.restore(Self.settings())
        #expect(window.settings.value != nil && window.model == nil)
        window.state.suspend()
        window.state.resume()
        #expect(window.model == nil)
        shared.setEnabled(true, for: "configuration")
        #expect(window.model != nil)
    }

    /// Two windows selecting directories for different tools must preserve each other's choices and the current
    /// app-wide appearance.
    @Test func interleavedChoicesMergeOnlyTheEditedToolAndRemainLocalOnResume() throws {
        let shared = WindowPreferences()
        shared.restore(Self.settings())
        let first = ConfigurationWindow(settings: shared)
        let second = ConfigurationWindow(settings: shared)
        let left = try #require(first.model)
        let right = try #require(second.model)
        left.selectSetup("left", of: .codex)
        first.settings.setAppearance(.light)
        right.selectSetup("right", of: .claudeCode)
        let codex = ShownSetup(tool: .codex, setup: "left")
        let claude = ShownSetup(tool: .claudeCode, setup: "right")
        #expect(shared.value?.shown == [codex, claude])
        #expect(shared.value?.appearance == .light)
        #expect(left.shown == [codex] && right.shown == [claude])
        first.state.suspend()
        first.state.resume()
        let restored = try #require(first.model)
        #expect(restored.shown == [codex])
        restored.selectSetup(nil, of: .codex)
        #expect(shared.value?.shown == [claude])
    }
}

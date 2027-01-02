// A single history entry stores the scope, tool, kind, and selection. When an external directory becomes unavailable,
// forward history must drop the old project too.
import Testing

@testable import Layerglass

struct NavigationTests {
    @MainActor
    @Test func collapsingConfigurationDoesNotNavigateAndHistoryRevealsItsDestination() {
        let model = ConfigurationModel()
        model.choose(.health, of: .claudeCode)
        let record = model.navigation.location.visitID
        model.configurationExpanded = false
        model.sidebarSelection = nil
        model.sidebarSelection = .summary
        #expect(model.navigation.location.visitID == record)
        #expect(model.sidebarSelection == nil)
        model.configurationExpanded = true
        #expect(model.sidebarSelection == .health)
        model.configurationExpanded = false
        model.move(by: -1)
        #expect(model.configurationExpanded)
        #expect(model.sidebarSelection == .summary)
    }

    @MainActor
    @Test func toolbarChangesOnlyWithScopeToolOrAvailableHistory() {
        let model = ConfigurationModel()
        #expect(!model.windowNavigation.back && !model.windowNavigation.forward)
        model.choose(.kind(.mcp), of: .claudeCode)
        let local = model.windowNavigation
        #expect(local.back && !local.forward)
        model.choose(.allFiles, of: .claudeCode)
        model.choose(.summary, of: .claudeCode)
        #expect(model.windowNavigation == local)
        model.visit(.project("temporary"), tool: .codex)
        #expect(model.projectID == "temporary")
        model.move(by: -1)
        #expect(model.projectID == nil && model.currentTool == .claudeCode)
        #expect(model.windowNavigation.forward)
        model.navigation.close(.project("temporary"))
        #expect(model.windowNavigation == local)
        model.changeTool(to: .codex)
        #expect(model.currentTool == .codex)
        model.move(by: -1)
        #expect(model.currentTool == .claudeCode)
        model.move(by: 1)
        #expect(model.currentTool == .codex)
    }

    @MainActor
    @Test func endingWindowInteractionRevokesDisclosureAndSearchButPreservesNavigation() {
        let model = ConfigurationModel()
        model.changeTool(to: .codex)
        let location = model.navigation.location
        let permission = model.disclosure
        model.searching = true
        model.searchEverywhere = true
        model.endWindowInteraction()
        #expect(!model.searching && !model.searchEverywhere)
        #expect(model.disclosure != permission)
        #expect(model.navigation.location == location)
    }

    @MainActor
    @Test func appearanceAndToolSelectionSurviveWithoutAConfigurationSnapshot() {
        let window = ConfigurationWindow()
        window.settings.restore(WindowModuleTests.settings())
        #expect(window.settings.appearance == .dark)
        window.state.suspend()
        window.settings.setAppearance(.light)
        #expect(window.model == nil)
        #expect(window.settings.appearance == .light)
        #expect(window.settings.value?.selectedTool == .codex)
    }

    @MainActor
    @Test func unavailablePreferenceDoesNotSelectAMissingMenuItemDuringDiscovery() {
        let model = ConfigurationModel()
        model.restorePreferences(WindowModuleTests.settings())
        model.receivedStartingTools([
            ToolHeading(id: .claudeCode, version: nil, status: .configurationOnly),
            ToolHeading(id: .codex, version: nil, status: .notFound),
        ])
        #expect(model.selectableTools == [.claudeCode])
        #expect(model.currentTool == .claudeCode)
    }

    @MainActor
    @Test func aChoiceDuringStartupSurvivesLatePreferencesWithoutInventingProjectTools() {
        let model = ConfigurationModel()
        #expect(model.selectableTools.isEmpty)
        model.receivedStartingTools([
            ToolHeading(id: .claudeCode, version: nil, status: .configurationOnly),
            ToolHeading(id: .codex, version: nil, status: .installed),
        ])
        #expect(model.selectableTools == [.claudeCode, .codex])
        #expect(model.currentTool == ToolId.supported.first)
        #expect(ToolId.supported.map(\.name) == ["Claude Code", "Codex", "OpenCode", "ZCode", "Kimi Code", "OpenClaw", "Antigravity CLI"])
        model.changeTool(to: .codex)
        let folder = ShownSetup(tool: .claudeCode, setup: "chosen")
        model.restorePreferences(Preferences(shown: [folder], appearance: .dark, selectedTool: .claudeCode))
        #expect(model.currentTool == .codex)
        #expect(model.shown == [folder])
        model.visit(.overview)
        #expect(model.currentTool == .codex)
        model.visit(.project("missing"))
        #expect(model.selectableTools.isEmpty)
        #expect(model.currentTool == nil)
        let untouched = ConfigurationModel()
        untouched.restorePreferences(Preferences(shown: [], appearance: .system, selectedTool: .codex))
        #expect(untouched.currentTool == .codex)
    }

    @MainActor
    @Test func missingProjectDoesNotOfferOrChangeLocalSelection() {
        let model = ConfigurationModel()
        model.changeTool(to: .codex)
        model.sidebarSelection = .health
        #expect(model.sidebarSelection == .health)
        model.sidebarSelection = .summary
        #expect(model.navigation.current == .overview)
        #expect(model.currentTool == .codex)
        model.visit(.project("unavailable"), tool: .codex, tab: .health)
        #expect(model.currentTool == nil)
        #expect(model.sidebarSelection == nil)
        #expect(model.visibleKinds.isEmpty)
        let previous = model.navigation
        model.sidebarSelection = .summary
        #expect(model.navigation == previous)
    }

    @MainActor
    @Test func anUnmatchedLocalCategoryHasOneOverviewAndRestoresThePreviousLocation() {
        let model = ConfigurationModel()
        model.choose(.kind(.codeIntelligence), of: .claudeCode)
        model.changeTool(to: .codex)
        #expect(model.navigation.current == .overview)
        #expect(model.sidebarSelection == .summary)
        #expect(model.currentTool == .codex)
        let here = model.navigation
        model.sidebarSelection = .summary
        #expect(model.navigation == here)
        model.move(by: -1)
        #expect(model.navigation.location.tab == .kind(.codeIntelligence))
        model.move(by: -1)
        #expect(model.navigation.current == .overview)
        #expect(model.navigation.location.tool == .claudeCode)
        model.move(by: 1)
        model.move(by: 1)
        #expect(model.navigation.current == .overview)
        #expect(model.currentTool == .codex)
        model.visit(.project("example"), tool: .claudeCode, tab: .kind(.codeIntelligence))
        model.choose(.summary, of: .codex)
        #expect(model.navigation.current == .project("example"))
        #expect(model.navigation.location.tab == .summary)
    }

    @MainActor
    @Test func resultsAreReusableOnlyWithinOneSearchScope() {
        let model = ConfigurationModel()
        let initial = model.searchContext
        model.choose(.health, of: .claudeCode)
        #expect(initial.hasSameScope(as: model.searchContext))
        model.changeTool(to: .codex)
        #expect(!initial.hasSameScope(as: model.searchContext))
        let codex = model.searchContext
        model.searching = true
        model.searchEverywhere = true
        #expect(!codex.hasSameScope(as: model.searchContext))
        model.searching = false
        #expect(codex.hasSameScope(as: model.searchContext))
        model.visit(.project("a"), tool: .codex)
        let first = model.searchContext
        model.visit(.project("b"), tool: .codex)
        #expect(!first.hasSameScope(as: model.searchContext))
    }

    @MainActor
    @Test func searchingForAToolOrAFileDoesNotSelectAnUnrelatedInstructionsPage() {
        let model = ConfigurationModel()
        var result = SearchResult(
            found: .tool, tool: .codex, project: nil, kind: nil, item: nil,
            file: nil, line: nil, revision: nil, title: "Codex", score: 1, hits: [])
        model.open(result)
        #expect(model.navigation.current == .overview)
        #expect(model.currentTool == .codex)
        result.project = "project"
        model.open(result)
        #expect(model.navigation.current == .project("project"))
        #expect(model.navigation.location.tab == .summary)
        result.project = nil
        result.found = .file
        result.file = "settings"
        model.open(result)
        #expect(model.sidebarSelection == .allFiles)
        #expect(model.panel.current == .file("settings", lines: nil))
        result.found = .line
        result.line = 3
        result.revision = "revision"
        result.project = "project"
        model.open(result)
        #expect(model.navigation.current == .project("project"))
        #expect(model.navigation.location.tab == .allFiles)
        #expect(model.panel.current == .file("settings", lines: 3...3, expectedRevision: "revision"))
    }

    @Test func openingANewCategoryDiscardsOnlyForwardHistory() {
        var nav = Navigation()
        nav.go(to: .tool(.claudeCode), tab: .health)
        nav.go(to: .tool(.claudeCode), tab: .shared)
        nav.move(by: -1)
        #expect(nav.location.tab == .health)
        nav.go(to: .tool(.claudeCode), tab: .health)
        #expect(nav.canGoForward)
        nav.go(to: .tool(.codex), tab: .health)
        #expect(!nav.canGoForward)
        nav.move(by: -1)
        #expect(nav.current == .tool(.claudeCode))
    }

    @Test func returningToAProjectRestoresToolCategoryAndSelectedItem() {
        var nav = Navigation()
        nav.go(to: .project("a"), tool: .claudeCode, tab: .kind(.claudeMd))
        var panel = PanelState()
        panel.open(.item("agents"), after: false)
        nav.remember(panel)
        nav.go(to: .project("a"), tool: .codex, tab: .kind(.codexInstructions))
        nav.move(by: -1)
        #expect(nav.location.panel.current == .item("agents"))
        #expect(nav.location.tool == .claudeCode)
        #expect(nav.location.tab == .kind(.claudeMd))
        nav.move(by: 1)
        #expect(nav.location.tool == .codex)
    }

    @Test func removingUnavailableProjectsPreservesOtherLocationsAndBoundsHistory() {
        var nav = Navigation()
        for index in 0..<180 { nav.go(to: .project("p\(index)")) }
        #expect(nav.history.count <= 100)
        nav.move(by: -1)
        nav.close(.project("p178"))
        #expect(nav.current == .project("p177"))
        nav.move(by: 1)
        #expect(nav.current == .project("p179"))
        #expect(!nav.pages.contains(.project("p178")))
    }

    @MainActor
    @Test func removingAnEarlierPreviewKeepsTheCurrentDetailAndItsForwardBranch() {
        let model = ConfigurationModel()
        model.visit(.project("temp"), tool: .codex)
        model.visit(.tool(.codex), tab: .allFiles)
        model.visit(.overview)
        model.move(by: -1)
        model.openFile("current", lines: 2...3)
        let detail = model.panel
        model.navigation.close(.project("temp"))
        #expect(model.panel == detail)
        #expect(model.navigation.canGoForward)
        model.move(by: 1)
        model.move(by: -1)
        #expect(model.panel == detail)
    }

    @MainActor
    @Test func removingAnEarlierPreviewCannotReopenAClosedDetail() {
        let model = ConfigurationModel()
        model.visit(.project("temp"), tool: .codex)
        model.visit(.tool(.codex), tab: .allFiles)
        model.openFile("closed")
        model.visit(.overview)
        model.move(by: -1)
        #expect(model.panel.isOpen)
        model.panel.close()
        model.navigation.close(.project("temp"))
        #expect(!model.panel.isOpen)
    }

    @MainActor
    @Test func changingSetupCannotRestoreDetailsFromTheOldFolder() {
        let model = ConfigurationModel()
        model.choose(.kind(.claudeMd), of: .claudeCode)
        model.openItem("old")
        model.visit(.overview)
        model.selectSetup("other", of: .claudeCode)
        model.move(by: -1)
        #expect(!model.panel.isOpen)
        #expect(model.reveal == nil)
    }

    @MainActor
    @Test func automaticSetupFallbackInvalidatesOnlyTheReplacedToolIncludingForwardVisits() {
        let model = ConfigurationModel()
        model.choose(.kind(.claudeMd), of: .claudeCode)
        model.openItem("claude")
        model.choose(.kind(.codexInstructions), of: .codex)
        model.openItem("codex")
        model.move(by: -1)
        #expect(model.panel.current == .item("claude"))
        model.invalidateReplacedSetups(from: [.codex: "a", .claudeCode: "b"], to: [.codex: "c", .claudeCode: "b"])
        #expect(model.panel.current == .item("claude"))
        model.move(by: 1)
        #expect(!model.panel.isOpen)
        model.move(by: -1)
        model.invalidateReplacedSetups(from: [.claudeCode: "b"], to: [:])
        #expect(!model.panel.isOpen)
        #expect(model.reveal == nil)
    }

    @Test func projectToolFollowsOnlyReachableHistory() {
        var nav = Navigation()
        nav.go(to: .project("p"), tool: .claudeCode)
        nav.go(to: .project("p"), tool: .codex)
        #expect(nav.lastTool(for: "p") == .codex)
        nav.move(by: -1)
        #expect(nav.lastTool(for: "p") == .claudeCode)
        nav.go(to: .project("other"), tool: .codex)
        #expect(!nav.canGoForward)
        #expect(nav.lastTool(for: "p") == .claudeCode)
        nav.close(.project("p"))
        #expect(nav.lastTool(for: "p") == nil)
        for index in 0..<110 { nav.go(to: .project("p\(index)"), tool: .codex) }
        #expect(nav.lastTool(for: "other") == nil)
    }

    @Test func switchingToolsMapsOnlyEquivalentCategories() {
        let equivalents: [(KindId, KindId)] = [
            (.claudeMd, .codexInstructions), (.settings, .codexConfig), (.skills, .codexSkills),
            (.mcp, .codexMcp), (.hooks, .codexHooks), (.plugins, .codexPlugins), (.subagents, .codexSubagents),
        ]
        for (claude, codex) in equivalents {
            #expect(KindTab.kind(claude).forTool(.codex) == .kind(codex))
            #expect(KindTab.kind(codex).forTool(.claudeCode) == .kind(claude))
        }
        for kind in [KindId.codeIntelligence, .outputStyles, .messaging, .workflows] {
            #expect(KindTab.kind(kind).forTool(.claudeCode) == .kind(kind))
            #expect(KindTab.kind(kind).forTool(.codex) == .summary)
        }
        for kind in [KindId.codexRules, .codexMemories] {
            #expect(KindTab.kind(kind).forTool(.codex) == .kind(kind))
            #expect(KindTab.kind(kind).forTool(.claudeCode) == .summary)
        }
        for tab in [KindTab.summary, .shared, .health, .allFiles] {
            #expect(tab.forTool(.codex) == tab)
            #expect(tab.forTool(.claudeCode) == tab)
        }
    }
}

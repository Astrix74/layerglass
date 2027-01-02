// The tool, project, and directory at the top of the window must carry over when switching modules. Uses the test
// host's in-memory preferences without reading local tools.
import Foundation
import Testing

@testable import Layerglass

@MainActor
struct ScopeHandoverTests {
    @MainActor private struct Window {
        let settings = WindowPreferences()
        let configuration: ConfigurationModule
        let improve: ImproveModule
        let state: WindowState

        init() {
            let scope = WindowScope()
            configuration = ConfigurationModule(settings: settings, scope: scope)
            improve = ImproveModule(settings: settings, scope: scope, reviews: ReviewCenter())
            state = WindowState(modules: [configuration, improve])
            settings.register(state)
            settings.restore(WindowModuleTests.settings())
        }
    }

    @Test func aNewModuleStartsWithTheToolAlreadyOnScreen() throws {
        let window = Window()
        try #require(window.configuration.model).choose(.health, of: .claudeCode)
        window.state.open(window.improve)
        #expect(window.improve.model?.place == .init(tool: .claudeCode))
    }

    @Test func theProjectAndItsNameFollowEvenWhenTheOtherModuleHasNotListedIt() throws {
        let window = Window()
        try #require(window.configuration.model).visit(.project("temporary"), tool: .codex)
        window.state.open(window.improve)
        let improve = try #require(window.improve.model)
        #expect(improve.place.project == "temporary")
        #expect(improve.projectTitle == window.configuration.model?.title(of: .project("temporary")))
    }

    @Test func aChoiceMadeInImproveShowsWhenGoingBack() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        window.state.open(window.improve)
        try #require(window.improve.model).openTool(.claudeCode)
        window.state.open(window.configuration)
        #expect(window.configuration.model === configuration && configuration.currentTool == .claudeCode)
    }

    @Test func theConfigurationRowsFollowAToolChosenInImproveWithOneHistoryEntry() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        let third = try #require(ToolId.supported.first { $0 != .claudeCode && $0 != .codex })
        configuration.choose(.health, of: .claudeCode)
        let before = configuration.navigation
        window.state.open(window.improve)
        let improve = try #require(window.improve.model)
        improve.openTool(.codex)
        #expect(configuration.currentTool == .codex && configuration.navigation.history == before.history + [.tool(.codex)])
        improve.openTool(third)
        #expect(configuration.currentTool == third && configuration.navigation.history == before.history + [.tool(third)])
        window.state.open(window.configuration)
        #expect(configuration.currentTool == third)
        configuration.move(by: -1)
        #expect(configuration.currentTool == .claudeCode && configuration.navigation.location.tab == .health)
    }

    @Test func choosingTheSameToolAgainInImproveReturnsToThePageLeftInConfiguration() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        configuration.choose(.health, of: .claudeCode)
        let before = configuration.navigation
        window.state.open(window.improve)
        let improve = try #require(window.improve.model)
        improve.openTool(.codex)
        improve.openTool(.claudeCode)
        #expect(configuration.navigation == before)
    }

    @Test func aCollapsedConfigurationGroupStaysCollapsedWhenTheToolChangesInImprove() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        configuration.choose(.health, of: .claudeCode)
        window.state.open(window.improve)
        window.configuration.expanded = false
        try #require(window.improve.model).openTool(.codex)
        #expect(configuration.currentTool == .codex && !window.configuration.expanded)
    }

    @Test func returningWithoutAChangeKeepsThePageAndItsHistory() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        configuration.choose(.health, of: .codex)
        let before = configuration.navigation
        window.state.open(window.improve)
        window.state.open(window.configuration)
        #expect(configuration.navigation == before)
    }

    @Test func aFolderChosenInOneModuleIsUsedByTheOther() throws {
        let window = Window()
        let configuration = try #require(window.configuration.model)
        configuration.selectSetup("work", of: .codex)
        window.state.open(window.improve)
        #expect(window.improve.model?.shown == [ShownSetup(tool: .codex, setup: "work")])
        try #require(window.improve.model).adopt(.init(tool: .codex))
        window.state.open(window.configuration)
        #expect(configuration.shown.isEmpty)
    }

    @Test func anotherClientReopensImproveSoBothReadTheSameWay() throws {
        let window = Window()
        window.state.open(window.improve)
        let first = try #require(window.improve.model)
        first.open("a", turn: 3)
        window.state.open(window.configuration)
        try #require(window.configuration.model).selectedClients[.codex] = "desktop"
        window.state.open(window.improve)
        let second = try #require(window.improve.model)
        #expect(first.retired && second !== first && second.clients == [.codex: "desktop"])
        #expect(second.place.session == nil && second.place.turn == nil && second.place.page == .sessions)
    }

    @Test func changingSetupWhileTheModuleIsOffDoesNotRestoreTheOldSession() throws {
        let window = Window()
        window.state.open(window.improve)
        let previous = try #require(window.improve.model)
        previous.openTool(.codex)
        previous.open("one", turn: 10)
        window.state.open(window.configuration)
        window.settings.setEnabled(false, for: "improve")
        try #require(window.configuration.model).selectSetup("two", of: .codex)
        window.settings.setEnabled(true, for: "improve")
        window.state.open(window.improve)
        let current = try #require(window.improve.model)
        #expect(current.place == .init(tool: .codex, setup: "two"))
        #expect(current.shown == [ShownSetup(tool: .codex, setup: "two")])
    }

    @Test func whatFinishesWhileTheWindowIsMinimizedIsKept() throws {
        let window = Window()
        window.state.open(window.improve)
        let old = try #require(window.improve.model)
        old.show(.results)
        old.look {
            $0.list(["a", "b", "c"])
            $0.handle("a")
            $0.handle("b")
        }
        window.state.suspend()
        old.visits.replace("a", with: "kept")
        old.visits.finish("a", handled: true)
        old.look { $0.settle() }
        window.state.resume()
        old.visits.finish("b", handled: false)
        let current = try #require(window.improve.model)
        #expect(current !== old && current.place.page == .results)
        #expect(current.place.look.listed == ["kept", "b", "c"] && current.place.look.handled == ["kept"])
        #expect(current.place.look.merged == ["kept"])
    }

    @Test func hidingTheWindowKeepsTheScopeOfTheModuleOnScreen() throws {
        let window = Window()
        window.state.open(window.improve)
        try #require(window.improve.model).openTool(.claudeCode)
        window.state.suspend()
        #expect(window.improve.model == nil && window.configuration.model == nil)
        window.state.resume()
        #expect(window.improve.model?.place.tool == .claudeCode)
        window.state.open(window.configuration)
        #expect(window.configuration.model?.currentTool == .claudeCode)
    }

    @Test func improveIsNotStartedUntilItIsOpened() {
        let window = Window()
        #expect(window.configuration.running && !window.improve.running)
        window.settings.setEnabled(false, for: "improve")
        window.state.open(window.improve)
        #expect(window.state.current === window.configuration && !window.improve.running)
    }
}

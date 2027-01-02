// Checks what the page and detail view show while project data is pending, after a failed read, or when the user
// switches tools.

import Foundation
import Testing

@testable import Layerglass

/// An item on This Mac and one in the project share an ID but have different names. OpenCode registers the MCP kind and
/// has no output styles.
private class SharedProject: Snapshot, @unchecked Sendable {
    static let openCode = ToolId(code: 3)

    static func kinds(_ name: String, _ ids: KindId...) -> [Kind] {
        ids.map { id in
            let item = Item(
                id: "same", group: .plain, source: .user, plugin: nil, name: name, file: "file", lines: nil,
                detail: .outputStyle(OutputStyle(description: nil, inUse: false, fields: [])))
            return Kind(id: id, files: [], items: [item], unread: [])
        }
    }

    override func windowReport() -> Report {
        let tools = [(ToolId.claudeCode, Self.kinds("machine", .outputStyles, .mcp)), (Self.openCode, Self.kinds("machine", .mcp))]
        return Report(
            registeredFolders: [],
            tools: tools.map { id, kinds in
                let setup = Setup(
                    id: "default", how: .default, home: "~", global: "~/.claude.json", provider: nil, providerIssue: nil, login: nil,
                    kinds: kinds, files: [], projects: [])
                return Tool(id: id, version: nil, status: .installed, setups: [setup])
            }, files: [], folderLinks: [])
    }

    override func projectRows(shown: [ShownSetup]) -> [ProjectRow] {
        let tools = [ToolId.claudeCode, Self.openCode].map {
            ProjectTool(tool: $0, setup: "default", used: true, lastUsed: nil, trust: true)
        }
        return [ProjectRow(preview: false, id: "project", name: "Project", path: "~/project", lastUsed: nil, tools: tools)]
    }

    override func setupView(shown: [ShownSetup]) -> SetupView {
        let scopes = [ToolId.claudeCode, Self.openCode].map {
            SetupDiagnostics(facts: emptyFacts, tool: $0, setup: "default", diagnostics: [])
        }
        return SetupView(
            installations: [], preview: nil, scopes: scopes, projects: projectRows(shown: shown),
            relations: ScopeRelations(usedBy: [], shared: [], sources: []))
    }

    override func projectView(tool: ToolId, project: String, shown: [ShownSetup]) throws -> ProjectView {
        ProjectView(
            facts: emptyFacts,
            configuration: ProjectConfiguration(
                kinds: Self.kinds("project", .outputStyles), files: [], settings: nil, diagnostics: []),
            relations: ScopeRelations(usedBy: [], shared: [], sources: []))
    }
}

/// Project queries always fail.
private final class UnreadableProject: SharedProject, @unchecked Sendable {
    override func projectView(tool: ToolId, project: String, shown: [ShownSetup]) throws -> ProjectView {
        throw LayerglassError.NotScanned
    }
}

@MainActor
struct ProjectStateTests {
    @Test func aProjectNeverBorrowsTheMachinesItemWhileItLoads() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        #expect(model.index.items["same"]?.item.name == "machine")

        model.visit(.project("project"), tool: .claudeCode)
        #expect(model.index.items["same"] == nil)
        guard case .loading = model.projectState("project") else {
            Issue.record("the project should still be loading")
            return
        }
        await model.loadProject("project")
        #expect(model.index.items["same"]?.item.name == "project")

        model.visit(.tool(.claudeCode))
        #expect(model.index.items["same"]?.item.name == "machine")
    }

    @Test func aFailedProjectGivesItsReasonUntilTheToolOrTheReportChanges() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(UnreadableProject(noHandle: .init()))
        await model.loadSidebar()
        model.visit(.project("project"), tool: .claudeCode)
        await model.loadProject("project")
        guard case .failed(let reason) = model.projectState("project") else {
            Issue.record("the project should report a load failure")
            return
        }
        #expect(reason == errorSentence(LayerglassError.NotScanned))
        #expect(model.index.items["same"] == nil)

        model.changeTool(to: SharedProject.openCode)
        guard case .loading = model.projectState("project") else {
            Issue.record("switching tools should reload the project")
            return
        }
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        await model.loadProject("project")
        guard case .ready = model.projectState("project") else {
            Issue.record("the project should be ready to display after the report changes")
            return
        }
    }

    @Test func aProjectIsReadAgainWhenItsFolderChangesWhileAnotherModuleIsShowing() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        model.visit(.project("project"), tool: .claudeCode)
        await model.loadProject("project")
        model.panel.open(.item("same"), after: false)
        model.leave()
        model.follow(
            .init(
                tool: .claudeCode, project: "project", projectName: nil,
                shown: [ShownSetup(tool: .claudeCode, setup: "default")], clients: [:]))
        #expect(model.visibleKinds.isEmpty)
        for _ in 0..<200 where model.visibleKinds.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(model.visibleKinds.map(\.id) == [.outputStyles])
        #expect(model.navigation.current == .project("project") && !model.panel.isOpen)
    }

    @Test func goingBackAfterTheFolderChangedDoesNotOpenAnOldDetail() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        model.visit(.project("project"), tool: .claudeCode)
        await model.loadProject("project")
        model.panel.open(.item("same"), after: false)
        model.visit(.overview, tool: .claudeCode)
        model.leave()
        model.follow(
            .init(
                tool: .claudeCode, project: nil, projectName: nil,
                shown: [ShownSetup(tool: .claudeCode, setup: "default")], clients: [:]))
        model.move(by: -1)
        #expect(model.navigation.current == .project("project") && !model.panel.isOpen)
    }

    @Test func aProjectOutsideTheShownSetupsIsAbsent() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        guard case .absent = model.projectState("elsewhere") else {
            Issue.record("an unregistered project shouldn't stay in the loading state")
            return
        }
    }

    @Test func changingToolsOpensTheSameCategoryOnlyWhenTheOtherToolHasIt() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        model.choose(.kind(.mcp), of: .claudeCode)
        model.changeTool(to: SharedProject.openCode)
        #expect(model.navigation.location.tab == .kind(.mcp))

        model.choose(.kind(.outputStyles), of: .claudeCode)
        model.changeTool(to: SharedProject.openCode)
        #expect(model.currentTool == SharedProject.openCode)
        #expect(model.navigation.current == .overview)
    }

    @Test func changingTheScopeStaysInTheSameCategory() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        await model.loadSidebar()
        let tool = ProjectTool(tool: .claudeCode, setup: "local", used: true, lastUsed: nil, trust: nil)
        let project = ProjectRow(preview: false, id: "project", name: "App", path: "~/app", lastUsed: nil, tools: [tool])
        model.choose(.kind(.mcp), of: .claudeCode)
        model.openScope(project)
        #expect(model.navigation.current == .project("project"))
        #expect(model.navigation.location.tab == .kind(.mcp))
        model.openScope(nil)
        #expect(model.navigation.current == .tool(.claudeCode))
        #expect(model.navigation.location.tab == .kind(.mcp))

        model.choose(.summary, of: .claudeCode)
        model.openScope(project)
        #expect(model.navigation.location.tab == .summary)
        model.openScope(nil)
        #expect(model.navigation.current == .overview)
    }

    @Test func aCategoryChosenBeforeTheReportArrivesTurnsIntoTheOverviewWhenTheToolLacksIt() async {
        let model = ConfigurationModel()
        model.visit(.tool(SharedProject.openCode), tab: .kind(.outputStyles))
        model.visit(.tool(.claudeCode), tab: .kind(.outputStyles))
        model.move(by: -1)
        await model.replaceSnapshot(SharedProject(noHandle: .init()))
        #expect(model.navigation.current == .overview)
        #expect(model.currentTool == SharedProject.openCode)
        model.move(by: 1)
        #expect(model.navigation.location.tab == .kind(.outputStyles))
    }
}

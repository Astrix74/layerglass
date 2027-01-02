// Snapshot queries and the Swift cache are both tied to the report and configuration selection in effect when the query
// starts.

import Foundation
import Testing

@testable import Layerglass

/// An empty kind has no instructions or callable skills.
var emptyFacts: ScopeFacts {
    ScopeFacts(order: ReadOrder(now: [], later: [], idle: []), incomplete: [], skills: [:])
}

/// Creates a snapshot for background queries using only a temporary project.
private class FixedSnapshot: Snapshot, @unchecked Sendable {
    override func windowReport() -> Report { Report(registeredFolders: [], tools: [], files: [], folderLinks: []) }

    override func projectRows(shown: [ShownSetup]) -> [ProjectRow] {
        [
            ProjectRow(
                preview: false, id: "project", name: "Project", path: "~/project", lastUsed: nil,
                tools: [ProjectTool(tool: .claudeCode, setup: "default", used: true, lastUsed: nil, trust: true)])
        ]
    }

    override func setupView(shown: [ShownSetup]) -> SetupView {
        #expect(!Thread.isMainThread)
        return SetupView(installations: [], preview: nil, scopes: [], projects: projectRows(shown: shown), relations: relations)
    }
    override func projectView(tool: ToolId, project: String, shown: [ShownSetup]) throws -> ProjectView {
        ProjectView(
            facts: emptyFacts, configuration: ProjectConfiguration(kinds: [], files: [], settings: nil, diagnostics: []),
            relations: relations)
    }
    var relations: ScopeRelations {
        ScopeRelations(usedBy: [], shared: [], sources: [])
    }
}

/// Two directories with the same name in one snapshot, plus a project that needs no parent directory to distinguish it.
private final class NamedProjects: FixedSnapshot, @unchecked Sendable {
    override func projectRows(shown: [ShownSetup]) -> [ProjectRow] {
        [("a", "app"), ("b", "app"), ("c", "docs")].map { parent, name in
            ProjectRow(preview: false, id: parent, name: name, path: "~/\(parent)/\(name)", lastUsed: nil, tools: [])
        }
    }
}

/// Blocks a background query until the test cancels or replaces the original request.
private final class QueryGate: Sendable {
    let entered = DispatchSemaphore(value: 0)
    let resume = DispatchSemaphore(value: 0)

    func pause() {
        entered.signal()
        _ = resume.wait(timeout: .now() + 5)
    }

    func waitUntilEntered() async -> Bool {
        await withCheckedContinuation { continuation in
            DispatchQueue.global().async {
                continuation.resume(returning: self.entered.wait(timeout: .now() + 5) == .success)
            }
        }
    }
}

/// Pauses report conversion to verify that the window can still use the previous snapshot during conversion.
private final class DelayedReport: FixedSnapshot, @unchecked Sendable {
    let gate = QueryGate()

    override func windowReport() -> Report {
        #expect(!Thread.isMainThread)
        gate.pause()
        return Report(registeredFolders: [RegisteredFolder(id: "new", path: "~/new", setups: [])], tools: [], files: [], folderLinks: [])
    }
}

/// Lets a sidebar query return after the caller cancels it.
private final class DelayedSidebar: FixedSnapshot, @unchecked Sendable {
    let gate = QueryGate()

    override func projectRows(shown: [ShownSetup]) -> [ProjectRow] {
        if !shown.isEmpty { gate.pause() }
        return super.projectRows(shown: shown)
    }
}

/// Lets a project query return after the caller cancels it.
private final class DelayedProject: FixedSnapshot, @unchecked Sendable {
    let gate = QueryGate()

    override func projectView(tool: ToolId, project: String, shown: [ShownSetup]) throws -> ProjectView {
        gate.pause()
        return try super.projectView(tool: tool, project: project, shown: shown)
    }
}

/// Delays revealing a secret to verify that a late result can't populate a different scope or report.
private final class DelayedSecret: FixedSnapshot, @unchecked Sendable {
    let gate = QueryGate()
    override func revealSecret(file: String, index: UInt32, revision: String) throws -> String {
        gate.pause()
        return "synthetic"
    }
}

/// Provides only the Claude directory to test directory fallback for another tool.
private final class ClaudeProject: FixedSnapshot, @unchecked Sendable {
    override func setupView(shown: [ShownSetup]) -> SetupView {
        let scope = SetupDiagnostics(facts: emptyFacts, tool: .claudeCode, setup: "default", diagnostics: [])
        return SetupView(installations: [], preview: nil, scopes: [scope], projects: projectRows(shown: shown), relations: relations)
    }
}

/// Both tools register the project.
private final class DualProject: FixedSnapshot, @unchecked Sendable {
    override func setupView(shown: [ShownSetup]) -> SetupView {
        let tools = [ToolId.claudeCode, .codex]
        let scopes = tools.map { SetupDiagnostics(facts: emptyFacts, tool: $0, setup: "default", diagnostics: []) }
        let row = ProjectRow(
            preview: false, id: "project", name: "Project", path: "~/project", lastUsed: nil,
            tools: tools.map { ProjectTool(tool: $0, setup: "default", used: true, lastUsed: nil, trust: true) })
        return SetupView(installations: [], preview: nil, scopes: scopes, projects: [row], relations: relations)
    }
}

/// Removes only the Codex project record and keeps both setups.
private final class RemainingProject: FixedSnapshot, @unchecked Sendable {
    override func setupView(shown: [ShownSetup]) -> SetupView {
        let scopes = [ToolId.claudeCode, .codex].map { SetupDiagnostics(facts: emptyFacts, tool: $0, setup: "default", diagnostics: []) }
        return SetupView(installations: [], preview: nil, scopes: scopes, projects: projectRows(shown: shown), relations: relations)
    }
}

@MainActor
struct SnapshotDataTests {
    @Test func unavailableHistoryDoesNotChooseTheDefaultTool() {
        let model = ConfigurationModel()
        model.move(by: -1)
        model.move(by: 1)
        #expect(model.preferredTool == nil)
        #expect(model.navigation.location.tool == nil)
    }

    @Test func losingAProjectToolCannotLeakItsDetailEvenWithoutASetupChange() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(DualProject(noHandle: .init()))
        model.visit(.project("project"), tool: .claudeCode)
        model.openItem("keep")
        model.visit(.project("project"), tool: .codex)
        model.openItem("gone")
        await model.replaceSnapshot(RemainingProject(noHandle: .init()))
        #expect(model.currentTool == .claudeCode)
        #expect(!model.panel.isOpen)
        model.move(by: -1)
        #expect(model.panel.current == .item("keep"))
        model.move(by: 1)
        #expect(!model.panel.isOpen)
    }

    @Test func unrelatedSetupAppearancePreservesProjectReadingPosition() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(RemainingProject(noHandle: .init()))
        model.visit(.project("project"), tool: .claudeCode)
        model.openItem("keep")
        await model.replaceSnapshot(ClaudeProject(noHandle: .init()))
        #expect(model.currentTool == .claudeCode)
        #expect(model.panel.current == .item("keep"))
    }

    @Test func aLateDisclosureCannotSurviveNavigationOrRefresh() async {
        for refresh in [false, true] {
            let model = ConfigurationModel()
            let old = DelayedSecret(noHandle: .init())
            await model.replaceSnapshot(old)
            let request = Task { try await model.revealSecret(file: "id", index: 0, revision: "same") }
            #expect(await old.gate.waitUntilEntered())
            if refresh { await model.replaceSnapshot(FixedSnapshot(noHandle: .init())) } else { model.visit(.tool(.codex)) }
            old.gate.resume.signal()
            let result = try? await request.value
            #expect(result == nil)
        }
    }

    @Test func projectLabelsOnlyUseNamesAndOffsetsFromTheCurrentSnapshot() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(NamedProjects(noHandle: .init()), refreshingVisible: true)
        model.visit(.project("a"), tab: .summary)
        #expect(model.windowTitle == "app — ~/a")
        model.visit(.project("a"), tab: .allFiles)
        #expect(model.windowTitle == "app — ~/a")
        #expect(model.title(of: .project("a")) == "app — ~/a")
        #expect(model.title(of: .project("b")) == "app — ~/b")
        #expect(model.title(of: .project("c")) == "docs")
        await model.replaceSnapshot(FixedSnapshot(noHandle: .init()), refreshingVisible: true)
        #expect(model.projectRow("a") == nil)
        #expect(model.currentSidebar?.repeatedNames.isEmpty == true)
    }

    @Test func aPreparedClientUsesTheLatestSetupAndNextReportVersion() async throws {
        let model = ConfigurationModel()
        let next = FixedSnapshot(noHandle: .init())
        let prepared = try await Task.detached {
            try PreparedSnapshot(next, shown: [], version: 1)
        }.value
        await model.replaceSnapshot(FixedSnapshot(noHandle: .init()))
        await model.show("another", of: .claudeCode).value
        await model.publish(prepared)
        #expect(model.snapshot === next)
        #expect(model.reportVersion == 2)
        #expect(model.currentSidebar?.shown == model.shown)
        #expect(model.currentSidebar?.shown.first?.setup == "another")
    }

    @Test func theWindowKeepsThePreviousSnapshotAndReportUntilTheNewReportIsReady() async {
        let model = ConfigurationModel()
        await model.replaceSnapshot(FixedSnapshot(noHandle: .init()))
        // Observe the lifetime through a weak reference only. The test itself mustn't become the last reader holding
        // the old snapshot.
        let previous = { [weak old = model.snapshot] in old }
        let next = DelayedReport(noHandle: .init())
        let replacing = Task { await model.replaceSnapshot(next) }
        #expect(await next.gate.waitUntilEntered())
        #expect(previous() != nil)
        #expect(model.snapshot === previous())
        #expect(model.report?.registeredFolders.isEmpty == true)
        next.gate.resume.signal()
        await replacing.value
        #expect(model.snapshot === next)
        #expect(previous() == nil)
        #expect(model.report?.registeredFolders.first?.id == "new")
    }

    @Test func cachesExpireAsSoonAsTheSetupSelectionOrReportChanges() async {
        let model = ConfigurationModel()
        let snapshot = FixedSnapshot(noHandle: .init())
        await model.replaceSnapshot(snapshot)
        await model.loadSidebar()
        model.navigation.go(to: .project("project"))
        await model.loadProject("project")
        #expect(model.currentSidebar != nil)
        #expect(model.projectData(for: "project") != nil)

        let refresh = model.show("another", of: .claudeCode)
        #expect(model.currentSidebar == nil)
        #expect(model.projectData(for: "project") == nil)
        await refresh.value
        await model.loadProject("project")
        #expect(model.projectData(for: "project") != nil)

        let previous = model.reportVersion
        await model.replaceSnapshot(snapshot)
        #expect(model.currentSidebar?.reportVersion == previous + 1)
        #expect(model.projects.map(\.id) == ["project"])
        #expect(model.projectData(for: "project") == nil)
    }

    @Test func switchingAnInstalledToolShowsProgressWhileItsIndexIsPending() async {
        let model = ConfigurationModel()
        let snapshot = DelayedSidebar(noHandle: .init())
        let tool = Tool(id: .claudeCode, version: nil, status: .installed, setups: [])
        await model.replaceSnapshot(snapshot)
        #expect(!model.isLoadingSetup(for: tool))
        let request = model.show("another", of: tool.id)
        #expect(await snapshot.gate.waitUntilEntered())
        #expect(model.isLoadingSetup(for: tool))
        #expect(model.pageSetup(of: tool) == nil)
        snapshot.gate.resume.signal()
        await request.value
        #expect(!model.isLoadingSetup(for: tool))
    }

    @Test func aCancelledSidebarQueryCannotFillTheCache() async {
        let model = ConfigurationModel()
        let snapshot = DelayedSidebar(noHandle: .init())
        await model.replaceSnapshot(snapshot)
        model.selectSetup("delayed", of: .claudeCode)
        let request = Task { await model.loadSidebar() }
        #expect(await snapshot.gate.waitUntilEntered())
        request.cancel()
        snapshot.gate.resume.signal()
        await request.value
        #expect(model.currentSidebar == nil)
        #expect(model.sidebarData?.shown.isEmpty == true)
    }

    @Test func aCancelledProjectQueryCannotFillTheCache() async {
        let model = ConfigurationModel()
        let snapshot = DelayedProject(noHandle: .init())
        await model.replaceSnapshot(snapshot)
        await model.loadSidebar()
        model.navigation.go(to: .project("project"))
        let request = Task { await model.loadProject("project") }
        #expect(await snapshot.gate.waitUntilEntered())
        request.cancel()
        snapshot.gate.resume.signal()
        await request.value
        #expect(model.projectData == nil)
    }

    @Test func anOlderProjectQueryCannotOverwriteANewerReportsCache() async {
        let model = ConfigurationModel()
        let old = DelayedProject(noHandle: .init())
        await model.replaceSnapshot(old)
        await model.loadSidebar()
        model.navigation.go(to: .project("project"))
        let request = Task { await model.loadProject("project") }
        #expect(await old.gate.waitUntilEntered())
        await model.replaceSnapshot(FixedSnapshot(noHandle: .init()))
        await model.loadSidebar()
        await model.loadProject("project")
        old.gate.resume.signal()
        await request.value
        #expect(model.projectData?.reportVersion == model.reportVersion)
        #expect(model.projectData(for: "project") != nil)
    }

    @Test func searchContextChangesWithTheSelectedSetupsAndTheReport() async {
        let model = ConfigurationModel()
        let before = model.searchContext
        model.show("another", of: .claudeCode)
        #expect(model.searchContext != before)
        let selected = model.searchContext
        let fallback = SearchContext(
            reportVersion: selected.reportVersion + 1, shown: selected.shown,
            selected: [.claudeCode: "fallback"], near: selected.near, language: selected.language,
            project: selected.project, everywhere: selected.everywhere)
        #expect(!selected.hasSameScope(as: fallback))
        await model.replaceSnapshot(FixedSnapshot(noHandle: .init()))
        #expect(model.searchContext != selected)
    }
}

/// Preparing a search passes the snapshot to the core. If the input has already been canceled, preparation mustn't
/// borrow the snapshot handle.
private final class CancelledSearchSnapshot: FixedSnapshot, @unchecked Sendable {
    override func uniffiCloneHandle() -> UInt64 {
        Issue.record("A cancelled search attempted to pass the snapshot to the core")
        return super.uniffiCloneHandle()
    }
}

extension SnapshotDataTests {
    @Test func replacingInputCancelsBothPhasesBeforeEnteringNativeCode() async {
        let model = ConfigurationModel()
        model.searchEverywhere = true
        let snapshot = CancelledSearchSnapshot(noHandle: .init())
        let task = Task { @MainActor in
            #expect(Task.isCancelled)
            let context = model.searchContext
            let names = await model.search(
                "mode", snapshot: snapshot, context: context,
                publishNames: { _ in Issue.record("Cancelled") })
            #expect(names.isEmpty)
            #expect(await model.search("mode", snapshot: snapshot, context: context).isEmpty)
        }
        task.cancel()
        await task.value
    }
}

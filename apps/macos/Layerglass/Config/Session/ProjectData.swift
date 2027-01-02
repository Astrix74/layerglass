// The rules compute kinds, files, merged settings, and diagnostics together for one project and tool. The page also
// needs its own index and "Used by" relationships so items such as hooks disabled by project settings reflect their
// project state. Recalculates on entering the project page, switching tools, or changing reports. Other pages don't use
// this data.

import Foundation

/// Data for one project in one tool.
struct ProjectData: Sendable {
    /// The project ID.
    let project: String
    /// The tool in view.
    let tool: ToolId
    /// The setup displayed for each tool at calculation time. Changing the selection invalidates this cache.
    let shown: [ShownSetup]
    /// Shared files and whether each tool uses them, from this snapshot.
    let sources: [SharedSource]
    /// The report version the interface used at calculation time.
    let reportVersion: Int
    /// Each kind that applies to this project, with the project's own items first.
    let kinds: [Kind]
    /// Source directories for this project, with the project root first and the current tool's configuration root
    /// immediately after it.
    let folders: [TopFolder]
    /// Merged settings or configuration files, or `nil` if the tool has no settings kind.
    let settings: ProjectSettings?
    /// Inline diagnostics from the same effective configuration.
    let diagnostics: DiagnosticIndex
    /// Maps every item ID declaring a key to the merged key. The detail column uses this for "Overrides" and
    /// "Overridden by".
    let merged: [String: MergedKey]
    /// The base index with the selected tool's items and scope facts replaced by the project's versions.
    let index: ReportIndex
    /// This page's "Used by" relationships by target ID.
    let usedBy: [String: [UsedBy]]
    /// Items and files on this page that another tool also reads, keyed by item or file ID.
    let shared: [String: [SharedWith]]

    /// Loads the current project's configuration and backreferences. Both the query and indexing run in the background.
    static func read(
        _ snapshot: Snapshot, row: ProjectRow, tool: ToolId, shown: [ShownSetup], version: Int,
        base: ReportIndex
    ) throws -> Self {
        try Task.checkCancellation()
        let view = try snapshot.projectView(tool: tool, project: row.id, shown: shown)
        try Task.checkCancellation()
        let configuration = view.configuration
        let relations = view.relations
        let uses = relations.usedBy
        let shared = relations.shared
        var index = base
        index.replace(tool: tool, kinds: configuration.kinds, facts: view.facts)
        var merged: [String: MergedKey] = [:]
        for key in configuration.settings?.merged ?? [] {
            for item in key.all { merged[item] = key }
        }
        try Task.checkCancellation()
        let first = [row.path, base.sources[tool]?.home].compactMap { $0 }
        let folders = FileTree.topFolders(configuration.files, metas: base.files, first: first)
        return Self(
            project: row.id, tool: tool, shown: shown, sources: relations.sources, reportVersion: version,
            kinds: configuration.kinds, folders: folders, settings: configuration.settings,
            diagnostics: DiagnosticIndex(configuration.diagnostics, incomplete: view.facts.incomplete), merged: merged, index: index,
            usedBy: Dictionary(grouping: uses, by: \.target),
            shared: Dictionary(grouping: shared.filter { $0.tool == tool }, by: \.target))
    }
}

/// A failed project query. Its reason no longer applies after a change of project, tool, setup, or report.
struct ProjectProblem {
    /// The project ID.
    let project: String
    /// The tool in view at query time.
    let tool: ToolId
    /// The setup displayed for each tool at query time.
    let shown: [ShownSetup]
    /// The report version at query time.
    let reportVersion: Int
    /// The reason shown to the user.
    let reason: String
}

/// The loading state of project data. The project page and detail column share this check so one can't report a missing
/// item while the other is still waiting.
enum ProjectState {
    case ready(ProjectData)
    case loading
    case failed(String)
    /// The project isn't in any displayed setup.
    case absent
}

extension ConfigurationModel {
    /// The loading state of data for project `id`.
    func projectState(_ id: String) -> ProjectState {
        if let data = projectData(for: id) { return .ready(data) }
        guard let tool = projectTool(id) else { return .absent }
        if let problem = projectProblem, problem.project == id, problem.tool == tool, problem.shown == shown,
            problem.reportVersion == reportVersion
        {
            return .failed(problem.reason)
        }
        return .loading
    }

    /// Uses the last selected tool still available for project `id`, falling back to the first tool in its record.
    /// Returns `nil` if the project isn't listed.
    func projectTool(_ id: String) -> ToolId? {
        guard let row = projectRow(id) else { return nil }
        if let chosen = navigation.lastTool(for: id), row.tools.contains(where: { $0.tool == chosen }) { return chosen }
        return row.tools.first?.tool
    }

    /// Loads project data in place of the project page while another module is visible so sidebar kinds still follow
    /// scope and file changes.
    func loadProjectWhileAway() {
        guard left != nil, let projectID else { return }
        Task { await loadProject(projectID) }
    }

    /// Loads project `id` for the current tool in the background. Missing inputs clear the data. On the main thread,
    /// discard stale results, install fresh data or record a query failure for the page.
    func loadProject(_ id: String) async {
        guard let snapshot, let row = projectRow(id), let tool = projectTool(id) else {
            projectData = nil
            return
        }
        guard projectData(for: id) == nil else { return }
        projectProblem = nil
        let (shown, version, base) = (self.shown, reportVersion, baseIndex)
        let worker = Task.detached(priority: .userInitiated) {
            try ProjectData.read(snapshot, row: row, tool: tool, shown: shown, version: version, base: base)
        }
        let result = await withTaskCancellationHandler {
            await worker.result
        } onCancel: {
            worker.cancel()
        }
        guard !Task.isCancelled, navigation.current == .project(id), projectTool(id) == tool, self.shown == shown,
            reportVersion == version
        else { return }
        switch result {
        case .success(let data): projectData = data
        case .failure(let error):
            projectData = nil
            projectProblem = ProjectProblem(
                project: id, tool: tool, shown: shown, reportVersion: version, reason: errorSentence(error))
        }
    }

    /// Finds the list row for item `id`. On a project page, multiple declarations of a key share one merged row with
    /// the effective declaration's ID. Opening or finding any declaration highlights that row and scrolls to it. Tool
    /// pages and unmerged keys use the item's own ID.
    func mergedRow(of id: String) -> String {
        guard case .project(let project) = navigation.current, let key = projectData(for: project)?.merged[id] else {
            return id
        }
        return key.winner
    }

    /// Data for project `id`, available only once computed for the tool currently in view.
    func projectData(for id: String) -> ProjectData? {
        guard let data = projectData, data.project == id, data.tool == projectTool(id),
            data.shown == shown, data.reportVersion == reportVersion
        else { return nil }
        return data
    }

    /// Counts merged keys for settings and configuration files on the project page, excluding "Written, but doesn't
    /// count". Counts items for other kinds.
    func projectCount(of kind: Kind, in data: ProjectData) -> Int {
        if kind.id == .settings || kind.id == .codexConfig, let settings = data.settings {
            return Int(settings.count)
        }
        return kind.items.count
    }
}

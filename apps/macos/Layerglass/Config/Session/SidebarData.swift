// Computes projects for the scope picker and tool page references together from one scan snapshot. The cache stores the
// displayed setups and report version at calculation time. The interface stops using old results when its context
// changes.

import Foundation

/// Query results for the sidebar and tool pages.
struct SidebarData: Sendable {
    /// Only installation or configuration evidence from this scan can populate the tool selector.
    var installations: [ToolInstallation] = []
    /// The setup displayed for each tool at calculation time.
    let shown: [ShownSetup]
    /// The index of files, items, and selected setups built in the background during the same pass.
    let index: ReportIndex
    /// The project authorized by the current picker selection, used to clear only its history when viewing ends.
    let preview: PreviewSession?
    /// Shared files and whether each tool uses them, from this snapshot.
    let sources: [SharedSource]
    /// The report version the interface used at calculation time.
    let reportVersion: Int
    /// Projects in the order supplied by the rules.
    let projects: [ProjectRow]
    /// Looks up project rows directly by ID to avoid scanning every project for each search result.
    let projectOffsets: [String: Int]
    /// Projects with the same name show their parent folders. Computes duplicate names once in the background per
    /// sidebar update.
    let repeatedNames: Set<String>
    /// What uses each item or file.
    let usedBy: [String: [UsedBy]]
    /// The items or files on each tool page that another tool also reads.
    let shared: [ToolId: [String: [SharedWith]]]
    /// Diagnostics for each tool's selected setup.
    let diagnostics: [ToolId: DiagnosticIndex]

    /// Indices always refer to the same immutable project array.
    func project(_ id: String) -> ProjectRow? {
        projectOffsets[id].map { projects[$0] }
    }

    /// Gets relationships and diagnostics from a single snapshot and builds the dictionaries in the background too.
    static func read(_ snapshot: Snapshot, report: Report, shown: [ShownSetup], version: Int) -> Self {
        let view = snapshot.setupView(shown: shown)
        let projects = view.projects
        var offsets: [String: Int] = [:]
        var names: Set<String> = []
        var repeated: Set<String> = []
        for (offset, row) in projects.enumerated() {
            if offsets[row.id] == nil { offsets[row.id] = offset }
            if !names.insert(row.name).inserted { repeated.insert(row.name) }
        }
        let relations = view.relations
        let uses = relations.usedBy
        let shared = relations.shared
        let issues = view.scopes
        return Self(
            installations: view.installations, shown: shown, index: ReportIndex(report: report, scopes: issues),
            preview: view.preview, sources: relations.sources, reportVersion: version, projects: projects,
            projectOffsets: offsets, repeatedNames: repeated,
            usedBy: Dictionary(grouping: uses, by: \.target),
            shared: Dictionary(grouping: shared, by: \.tool).mapValues { Dictionary(grouping: $0, by: \.target) },
            diagnostics: Dictionary(
                uniqueKeysWithValues: issues.map { ($0.tool, DiagnosticIndex($0.diagnostics, incomplete: $0.facts.incomplete)) }))
    }
}

extension ConfigurationModel {
    /// A directory disappearing or returning can change the setup Rust selects even when preferences stay the same. Old
    /// IDs must never be interpreted in the new directory.
    func invalidateReplacedSetups(from old: [ToolId: String], to new: [ToolId: String]) {
        let changed = Set(old.keys).union(new.keys).filter { old[$0] != new[$0] }
        guard !changed.isEmpty else { return }
        navigation.clearDetails(for: changed)
        if currentTool.map(changed.contains) != false {
            panel.close()
            panelMemory.forget()
        }
    }

    /// Sidebar data matching the current report and setup selections, empty until fresh results arrive.
    var currentSidebar: SidebarData? {
        guard let data = sidebarData, data.shown == shown, data.reportVersion == reportVersion else { return nil }
        return data
    }

    /// Loads projects for the scope picker and "Used by" relationships for tool pages unless the current data already
    /// matches. Discards stale results if the report, setup selection or request changes. Then removes obsolete project
    /// pages from history (see `forgetProjectPages`). Cleanup is more thorough when `forgetting` is true after a setup
    /// switch or folder removal.
    func loadSidebar(forgetting: Bool = false) async {
        guard let snapshot, let report else { return }
        let (shown, version) = (self.shown, reportVersion)
        sidebarRequests += 1
        let request = sidebarRequests
        if forgetting { forgetPending = true }
        // If adding or removing a directory already published the same selections, clean up history without rebuilding
        // the entire index again.
        if currentSidebar != nil {
            forgetProjectPages(all: forgetPending)
            forgetPending = false
            return
        }
        let worker = Task.detached(priority: .userInitiated) {
            SidebarData.read(snapshot, report: report, shown: shown, version: version)
        }
        let data = await withTaskCancellationHandler {
            await worker.value
        } onCancel: {
            worker.cancel()
        }
        guard !retired, !Task.isCancelled, shown == self.shown, version == reportVersion, request == sidebarRequests else { return }
        installSidebar(data, previousTool: currentTool)
    }

    /// Publishes the sidebar with the matching report version, then removes projects that no longer exist.
    func installSidebar(_ data: SidebarData, previousTool: ToolId?) {
        let old = sidebarData
        let previous = old?.preview
        sidebarData = data
        if let old, old.shown == data.shown, old.index.selected != data.index.selected {
            invalidateReplacedSetups(from: old.index.selected, to: data.index.selected)
        }
        // A project with the same name may remain only in another tool. Reconcile unavailable tools in history before
        // deciding whether the current detail entry still belongs.
        navigation.reconcileProjects(in: data)
        navigation.reconcileKinds { tool($0).flatMap(pageSetup(of:))?.kinds }
        if previousTool != currentTool {
            panel.close()
            panelMemory.forget()
        }
        if let session = previous, session != data.preview {
            let previous = session.project
            // Once temporary access ends or is replaced, prevent back navigation, forward navigation, and cross-scope
            // searches from reopening old details.
            searching = false
            if projectData?.project == previous { projectData = nil }
            if navigation.current == .project(previous) {
                panel.close()
                panelMemory.forget()
                projectProblem = nil
            }
            navigation.close(.project(previous))
        }
        forgetProjectPages(all: forgetPending)
        forgetPending = false
        loadProjectWhileAway()
    }

    /// Removes obsolete pages from back and forward history to avoid empty pages titled "Project". If the tool still
    /// records the folder, always removes its page when the folder is gone or the tool was never used there. If the
    /// record itself is missing, removes the page only when `all` is true because a setup switch or folder removal
    /// makes the absence definitive. During a refresh triggered by a file change, `.claude.json` may be briefly
    /// unreadable while being rewritten. Keeps the page in that case so the project can return when the file is
    /// readable.
    private func forgetProjectPages(all: Bool) {
        guard let rows = currentSidebar?.projectOffsets else { return }
        // On a normal refresh, check only the bounded history. Distinguish invalid projects from temporarily unreadable
        // records only when a project in history is no longer visible.
        let missing = navigation.pages.compactMap { page -> String? in
            guard case .project(let id) = page, rows[id] == nil else { return nil }
            return id
        }
        guard !missing.isEmpty else { return }
        let recorded: Set<String> = all ? [] : Set((report?.tools ?? []).flatMap { shownSetup(of: $0)?.projects ?? [] }.map(\.id))
        for id in missing where all || recorded.contains(id) {
            navigation.close(.project(id))
        }
    }

}

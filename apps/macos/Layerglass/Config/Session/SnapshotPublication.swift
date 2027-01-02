// ConfigurationModel publishes startup and refresh results in sequence. The selected scope is prepared in the
// background so the window receives the report, index, and navigation together.
import Foundation

extension ConfigurationModel {
    /// Creates the core only on entering Configuration. Once the previous watchers are released, opens the core and
    /// completes the first read in the background while the main thread builds the window. Returns to the main thread
    /// only to publish all results together.
    func start(after cleanup: Task<Void, Never>?) {
        guard !UnitTestHost.active, !retired, refreshing == nil else { return }
        let first = FirstReading(
            opened: opened, clients: selectedClients, shown: shown, version: reportVersion + 1,
            progress: WindowScanProgress(model: self))
        let reading = Task.detached(priority: .userInitiated) {
            await cleanup?.value
            return await withFileWatcherPriority { Result { try first.read() } }
        }
        refreshing = Task {
            let result = await reading.value
            guard !retired else { return }
            switch result {
            case .success(let prepared):
                await publish(prepared)
            case .failure(let error):
                phase = .failed(errorSentence(error))
                return
            }
            guard !retired else { return }
            phase = .ready
            startingTools = []
            startWatching()
        }
    }

    /// Publishes directly only if the window still expects this version and the setup selection matches. If a refresh
    /// occurred while queued, prepares the data again using the current selection.
    func publish(_ prepared: PreparedSnapshot) async {
        guard !retired, !Task.isCancelled else { return }
        guard prepared.sidebar.shown == shown, prepared.sidebar.reportVersion == reportVersion + 1 else {
            await replaceSnapshot(prepared.snapshot)
            return
        }
        installSnapshot(prepared.snapshot, report: prepared.report, sidebar: prepared.sidebar)
    }

    /// The app has already read all preferences. Configuration uses only the tool and selected directories.
    func restorePreferences(_ saved: Preferences) {
        shown = saved.shown
        if preferredTool == nil { preferredTool = saved.selectedTool }
    }

    /// Uses the complete data if the snapshot arrives first. Late discovery notifications can't bring back the loading
    /// page.
    func receivedStartingTools(_ tools: [ToolHeading]) {
        if !retired && phase == .loading && snapshot == nil { startingTools = tools }
    }

    /// Publishes the snapshot, report, and matching index in a single main-thread update. All queries that depend on
    /// the report version share this boundary.
    private func installSnapshot(_ next: Snapshot, report: Report, sidebar: SidebarData) {
        // Save the project's actual tool first. The currentSidebar property is briefly unavailable between the report
        // version change and publication of the new index.
        let previousTool = currentTool
        // Use this installation list for both manual switching and background fallback. Keep missing IDs out of window
        // restoration.
        selectedClients = selectedClients.filter { tool, id in
            sidebar.installations.first { $0.name == tool.name }?.clients.first?.id == id
        }
        snapshot = next
        self.report = report
        disclosure += 1
        reportVersion = sidebar.reportVersion
        projectData = nil
        installSidebar(sidebar, previousTool: previousTool)
    }

    /// For a refresh within the same scope, prepares the sidebar and open project in the background before publishing
    /// the report, index, and page together. If snapshot access has been revoked, leaves the window unchanged until the
    /// revoking operation installs the replacement.
    func replaceSnapshot(_ next: Snapshot, refreshingVisible: Bool = false) async {
        guard !retired else { return }
        guard let report = await Task.detached(priority: .userInitiated, operation: { next.windowReport() }).value else { return }
        while !retired && !Task.isCancelled {
            let selection = shown
            let version = reportVersion + 1
            let visibleProject: String? = if refreshingVisible, case .project(let id) = navigation.current { id } else { nil }
            let previousTool = visibleProject.flatMap { projectTool($0) }
            let (sidebar, prepared) = await Task.detached(priority: .userInitiated) {
                let sidebar = SidebarData.read(next, report: report, shown: selection, version: version)
                let project = visibleProject.flatMap { id -> ProjectData? in
                    guard let tool = previousTool, let row = sidebar.project(id),
                        row.tools.contains(where: { $0.tool == tool })
                    else { return nil }
                    return try? ProjectData.read(next, row: row, tool: tool, shown: selection, version: version, base: sidebar.index)
                }
                return (sidebar, project)
            }.value
            guard selection == shown else { continue }
            guard !retired, !Task.isCancelled else { return }
            guard reportVersion + 1 == version else { return }
            installSnapshot(next, report: report, sidebar: sidebar)
            if let prepared, navigation.current == .project(prepared.project), projectTool(prepared.project) == prepared.tool {
                projectData = prepared
                projectProblem = nil
            }
            return
        }
    }
}

/// Reads the report and sidebar in sequence from the same snapshot and returns to the main thread only when both are
/// ready.
struct PreparedSnapshot: Sendable {
    let snapshot: Snapshot
    let report: Report
    let sidebar: SidebarData

    /// Prevents an empty report from replacing the window's contents after read access expires.
    init(_ snapshot: Snapshot, shown: [ShownSetup], version: Int) throws {
        guard let report = snapshot.windowReport() else { throw LayerglassError.NotScanned }
        self.snapshot = snapshot
        self.report = report
        sidebar = SidebarData.read(snapshot, report: report, shown: shown, version: version)
    }
}

/// The first read for a new window. Captures window selections on the main thread before starting, then runs entirely
/// in the background.
private struct FirstReading: Sendable {
    let opened: OpenedCore
    let clients: [ToolId: String]
    let shown: [ShownSetup]
    /// The version number this report will have once installed in the window.
    let version: Int
    let progress: WindowScanProgress

    /// Opens the core, scans the disk once, and prepares the window's report and sidebar. Takes a few hundred
    /// milliseconds and must run off the main thread. Throws if the window is already inactive.
    func read() throws -> PreparedSnapshot {
        let core = try opened.open { try Core(volumes: mountedVolumesForApp(), clients: clients) }
        let snapshot = try core.scanReporting(progress: progress)
        return try PreparedSnapshot(snapshot, shown: shown, version: version)
    }
}

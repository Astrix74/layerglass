// Search runs in two background steps. FileSearch.prepare matches names in the current scope. Once typing pauses,
// PendingSearch.complete merges in text matches. Opening a result jumps to the item or matching file line.

import Foundation

/// The report, setup selections, tool on the current page, and interface language for one search. Checks these values
/// when displaying results and again on click.
struct SearchContext: Hashable, Sendable {
    /// The report version the interface uses.
    let reportVersion: Int
    /// The setup displayed for each tool.
    let shown: [ShownSetup]
    /// The setups the core actually selected in this snapshot. If the preferred directory is no longer valid, the
    /// selection falls back to an available directory.
    let selected: [ToolId: String]
    /// The tool on the current page. Its results rank slightly higher.
    let near: ToolId?
    /// The language used for kind titles.
    let language: Language
    /// Identifies projects by ID so projects with identically named directories are searched separately.
    let project: String?
    /// Limits searches to the current tool and scope by default.
    let everywhere: Bool

    /// Preserves the reading position on refresh within a scope. Changing directories, projects, tools, languages, or
    /// search scope rules out even temporary reuse of previous matches.
    func hasSameScope(as other: SearchContext) -> Bool {
        near == other.near && project == other.project && everywhere == other.everywhere
            && language == other.language && shown == other.shown && selected == other.selected
    }
}

extension ConfigurationModel {
    var searchContext: SearchContext {
        let project: String? = if case .project(let id) = navigation.current { id } else { nil }
        return SearchContext(
            reportVersion: reportVersion, shown: shown, selected: baseIndex.selected, near: currentTool,
            language: Language.current, project: project, everywhere: searchEverywhere)
    }

    /// Uses one snapshot and cancellation token per input. Publishes name matches first, then merges text matches using
    /// the same ranking once typing pauses.
    func search(
        _ text: String, snapshot: Snapshot, context: SearchContext,
        publishNames: (([ResultGroup]) -> Void)? = nil
    ) async -> [ResultGroup] {
        guard !Task.isCancelled else { return [] }
        let operation: FileSearch
        if context.everywhere {
            operation = FileSearch()
        } else if let tool = context.near {
            operation = FileSearch.scoped(tool: tool, project: context.project)
        } else {
            return []
        }
        return await withTaskCancellationHandler {
            let immediate = publishNames != nil
            let (request, names) = await Task.detached(priority: .userInitiated) {
                let request = operation.prepare(
                    snapshot: snapshot, query: readQuery(text: text),
                    near: context.near, language: context.language, shown: context.shown)
                return (request, immediate ? request?.names() ?? [] : [])
            }.value
            guard !Task.isCancelled, let request, self.snapshot === snapshot, context == searchContext else { return [] }
            if let publishNames {
                publishNames(names)
                do { try await Task.sleep(for: .milliseconds(Layout.textSearchWaitMilliseconds)) } catch { return [] }
            }
            guard !Task.isCancelled, self.snapshot === snapshot, context == searchContext else { return [] }
            let page = await Task.detached(priority: .userInitiated) { request.complete() }.value
            guard !Task.isCancelled, self.snapshot === snapshot, context == searchContext else { return [] }
            if page.changedFiles { refreshChangedSnapshot(context.reportVersion) }
            return page.groups
        } onCancel: {
            operation.cancel()
        }
    }

    /// Pages shown for empty search input, most recently visited first and excluding the current page.
    var recentPages: [Page] {
        var seen: Set<Page> = [navigation.current]
        var pages: [Page] = []
        for page in navigation.history.reversed() where seen.insert(page).inserted {
            pages.append(page)
            if pages.count == Layout.searchRecentPages { break }
        }
        return pages
    }

    /// Navigates to the result's page, selects its kind, and opens the item. For project results, selects the
    /// corresponding tool on the project page. File and line results open the whole file in the detail column with the
    /// matching line highlighted when applicable.
    func open(_ result: SearchResult) {
        switch result.found {
        case .tool, .project:
            if let project = result.project {
                visit(.project(project), tool: result.tool, tab: .summary)
            } else if result.found == .tool {
                visit(.overview, tool: result.tool)
            }
        case .kind, .item:
            visitSource(tool: result.tool, project: result.project, kind: result.kind)
            if let item = result.item {
                openItem(item)
                // Scroll the middle column to the item's row so the user can see where it sits in the list.
                reveal = item
            }
        case .file, .line:
            visitSource(tool: result.tool, project: result.project, kind: nil)
            if let file = result.file {
                let lines = result.line.map { $0...$0 }
                // If this file and line are already open, redraw the view and return to that line.
                if panel.current == .file(file, lines: lines, expectedRevision: result.revision) {
                    panel.showAgain()
                } else {
                    openFile(file, lines: lines, expectedRevision: result.revision)
                }
            }
        }
    }
}

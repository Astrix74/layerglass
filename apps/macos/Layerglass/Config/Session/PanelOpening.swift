// Opens list rows, search results, and linked files in the detail column. Also lets users view the same file in another
// tool. `PanelState` tracks opened entries. Starting again from the list or search clears the previous entries' state
// in `PanelMemory`.

import Foundation

extension ConfigurationModel {
    /// Shows the same file in another tool. On a project page, stays in that project if the other tool also recorded
    /// it. Otherwise opens the other tool's page. If the tool has an item, switches to its kind and opens it. Otherwise
    /// opens the file.
    func openShared(_ shared: SharedWith) {
        openSource(shared.file, tool: shared.by, item: shared.item, kind: shared.kind)
    }

    /// Navigates from Sharing to the location where a tool reads this file.
    func openShared(_ entry: SourceEntry) {
        openSource(entry.file, tool: entry.tool, item: entry.item, kind: entry.kind)
    }

    private func openSource(_ file: String, tool: ToolId, item: String?, kind: KindId?) {
        let project = projectID.flatMap { id in
            projectRow(id)?.tools.contains(where: { $0.tool == tool }) == true ? id : nil
        }
        visitSource(tool: tool, project: project, kind: kind)
        if let item {
            openItem(item)
            // Scroll the middle column to the item's row.
            reveal = item
        } else {
            openFile(file)
        }
    }

    /// Opens item `id` in the detail column. If `after` is true, appends it after the current entry so the user can go
    /// back. Otherwise starts fresh.
    func openItem(_ id: String, after: Bool = false) {
        open(.item(id), after: after)
    }

    /// Gets a member reference from the component root the user just expanded so the source can be checked again after
    /// a snapshot change.
    func openResource(_ id: String, in root: String, snapshot: Snapshot) throws {
        let source = try snapshot.resourceFile(root: root, id: id)
        open(.resource(SelectedResource(id: id, source: source)), after: true)
    }

    /// Opens file `id` in the detail column and highlights `lines`. The `after` flag works as in `openItem`.
    func openFile(
        _ id: String, lines: ClosedRange<UInt32>? = nil, expectedRevision: String? = nil, after: Bool = false
    ) {
        let revision = lines == nil ? nil : (expectedRevision ?? index.files[id]?.revision)
        open(.file(id, lines: lines, expectedRevision: revision), after: after)
    }

    /// Opens `entry` in the detail column. Opening from the list or search with `after` false clears the previous
    /// chain's state and starts at the top even for its original entry. Clicking the currently displayed entry again
    /// changes nothing and preserves its state.
    private func open(_ entry: PanelEntry, after: Bool) {
        // Cancel the pending scroll to a search result if the user opens something else.
        reveal = nil
        if !after, panel.current != entry { panelMemory.forget() }
        panel.open(entry, after: after)
    }
}

// Remembers folder expansion, expanded value nodes and scroll positions. Going back from a file recreates the item's
// view, so it needs this state to restore the folder and reading position. Views read the store on appearance and write
// back changes without observing it. Closing the column or starting from a different list or search entry clears the
// store (see `ConfigurationModel.panel` and `PanelOpening.swift`).

import CoreGraphics

/// State remembered by the detail column.
@MainActor final class PanelMemory {
    /// Tracks subdirectories the user expanded (true) or collapsed (false) by `DirectoryRow.place` for each detail
    /// entry.
    var folders: [PanelEntry: [String: Bool]] = [:]
    /// The scroll position for each entry.
    var offsets: [PanelEntry: CGFloat] = [:]
    /// Stores expanded value nodes for each detail entry by the core's stable `Entry.id` so adding blank lines to the
    /// file preserves node identity.
    var expandedValues: [PanelEntry: Set<String>] = [:]

    /// Keeps only pages the user can return to. A cycle of links may leave the same ID earlier in history.
    func keepOnly(_ entries: [PanelEntry]) {
        let active = Set(entries)
        folders = folders.filter { active.contains($0.key) }
        offsets = offsets.filter { active.contains($0.key) }
        expandedValues = expandedValues.filter { active.contains($0.key) }
    }

    /// Clears all remembered state.
    func forget() {
        folders = [:]
        offsets = [:]
        expandedValues = [:]
    }
}

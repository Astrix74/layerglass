// Selects visible rows from the core's preorder list and labels array members by position among their siblings. Only
// the presentation changes. Values and sources come from the core.

import Foundation

/// A value and its display name on one detail row.
struct ValueRow: Identifiable {
    /// The original node with its stable ID, complete value, and actual source.
    let entry: Entry
    /// An object member's key or an array member's position starting at 0.
    let name: String
    /// SwiftUI uses the core's stable ID to preserve row identity when blank lines are added or values change.
    var id: String { entry.id }
}

/// The on-screen layout of the preorder list of values.
enum ValueRows {
    /// Returns rows visible under the expansion state `expanded`. Collapsed nodes hide all their descendants while
    /// later siblings remain visible.
    static func visible(_ entries: [Entry], expanded: Set<String>) -> [ValueRow] {
        var rows: [ValueRow] = []
        var hiddenBelow: UInt32?
        var positions: [Int: Int] = [:]
        for entry in entries {
            let depth = Int(entry.depth)
            let position = positions[depth, default: 0]
            positions[depth] = position + 1
            // This item starts a new group of children. Restart array positions at 0 for the next level.
            positions[depth + 1] = 0
            if let hiddenBelow, entry.depth > hiddenBelow { continue }
            hiddenBelow = nil
            rows.append(ValueRow(entry: entry, name: entry.name ?? "[\(position)]"))
            if entry.shape.isNested, !expanded.contains(entry.id) { hiddenBelow = entry.depth }
        }
        return rows
    }
}

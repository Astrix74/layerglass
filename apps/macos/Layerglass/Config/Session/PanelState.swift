// ConfigurationModel records list selections and jumps within details in this page's history. The detail column
// displays the entry in `current`. Going back restores the previous item or file location.

/// A directory member the user opened. The lightweight core reference doesn't retain the old snapshot. Navigation
/// compares members by ID.
struct SelectedResource: Hashable, Sendable {
    /// The ID this window uses to compare resources and return to the same open resource.
    let id: String
    /// The resource reference from a registered directory, used to verify this member in later snapshots.
    let source: ResourceFile

    /// Compares navigation IDs so refreshing a resource reference doesn't add a history entry.
    static func == (lhs: Self, rhs: Self) -> Bool { lhs.id == rhs.id }
    /// Hashes the same ID used for equality to keep navigation collections consistent.
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

/// An entry in the detail column.
enum PanelEntry: Hashable, Sendable {
    case item(String)
    /// A member opened by descending through a component directory. After a refresh, checks it again against the
    /// currently registered component root.
    case resource(SelectedResource)
    /// A file, the lines to highlight, and their revision. The last two are empty when no lines were requested.
    case file(String, lines: ClosedRange<UInt32>?, expectedRevision: String? = nil)
}

/// The detail column's state.
struct PanelState: Equatable, Sendable {
    /// Entries in opening order. An empty list means the column is closed.
    private(set) var entries: [PanelEntry] = []
    /// Reserves space for the entry selected in the list and uses the remaining capacity for recent link destinations.
    private static let capacity = 100
    /// The detail column expands to cover the entire page while the sidebar and toolbar stay in place.
    var filled = false

    var isOpen: Bool { !entries.isEmpty }

    /// The current entry, or `nil` when closed.
    var current: PanelEntry? { entries.last }

    var canGoBack: Bool { entries.count > 1 }

    /// The first entry opened, or `nil` when closed. All subsequent entries follow links from that starting point.
    var root: PanelEntry? { entries.first }

    /// Counts how often search reopens the current entry. The detail column redraws and returns to the requested line
    /// without changing back or forward history.
    private(set) var shownAgain = 0

    /// Redraws and returns to the requested location when search reopens the current entry, for example after the user
    /// scrolls away and finds the same line again.
    mutating func showAgain() {
        shownAgain += 1
    }

    /// Opens `entry` unless it's already visible. A click inside the detail column sets `after` to true and appends the
    /// entry after the current one. A list click sets it to false and starts fresh.
    mutating func open(_ entry: PanelEntry, after: Bool) {
        guard entry != current else { return }
        if after, isOpen {
            if entries.count == Self.capacity { entries.remove(at: 1) }
            entries.append(entry)
        } else {
            entries = [entry]
        }
    }

    /// The detail column supports only back navigation. Pops the last entry and releases its member reference.
    mutating func back() {
        if canGoBack { entries.removeLast() }
    }

    /// Closes the detail column, clears all entries, and exits full-width mode.
    mutating func close() {
        self = PanelState()
    }
}

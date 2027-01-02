// A bounded history of visits within a window. Each module defines what a location means and which entries are invalid.
// The container maintains the forward history and cursor.

/// Each instance accepts only its module's location type. The history always contains at least the current entry.
struct VisitHistory<Entry: Equatable & Sendable>: Equatable, Sendable {
    /// All entries, including forward history. Modules can use this list to release state associated with entries that
    /// have left the history.
    private(set) var entries: [Entry]
    /// The index of the current entry.
    private var cursor = 0
    /// The maximum number of entries, including the current location.
    private let capacity: Int

    /// Starts an independent history at the module's initial location.
    init(_ initial: Entry, capacity: Int) {
        precondition(capacity > 0)
        self.capacity = capacity
        entries = [initial]
    }

    /// Updating the current visit's state in place preserves forward history.
    var current: Entry {
        get { entries[cursor] }
        set { entries[cursor] = newValue }
    }

    /// Considers only the current and past locations when restoring a recent selection.
    var visited: ArraySlice<Entry> { entries[...cursor] }
    var canGoBack: Bool { cursor > 0 }
    var canGoForward: Bool { cursor + 1 < entries.count }

    /// Discards forward history before starting a new branch. Evicts only the oldest entry if the history exceeds
    /// capacity.
    mutating func append(_ entry: Entry) {
        entries.removeSubrange((cursor + 1)...)
        entries.append(entry)
        if entries.count > capacity { entries.removeFirst() }
        cursor = entries.count - 1
    }

    /// Leaves the current location unchanged if the move would go out of bounds.
    mutating func move(by step: Int) {
        guard step >= -cursor, step < entries.count - cursor else { return }
        cursor += step
    }

    /// Rechecks all entries, including forward history, when access or availability changes.
    mutating func updateAll(_ update: (inout Entry) -> Void) {
        for index in entries.indices { update(&entries[index]) }
    }

    /// If the current entry is removed, returns to the nearest valid previous entry or, failing that, the first valid
    /// forward entry. Uses `fallback` only if all entries are invalid.
    mutating func removeAll(where invalid: (Entry) -> Bool, fallback: @autoclosure () -> Entry) {
        var next = 0
        var kept: [Entry] = []
        for (index, entry) in entries.enumerated() where !invalid(entry) {
            if index <= cursor { next = kept.count }
            kept.append(entry)
        }
        entries = kept.isEmpty ? [fallback()] : kept
        cursor = next
    }
}

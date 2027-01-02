// A place in Improve's back and forward history, including the tool, scope, page, and how the page looked at the time.
import Foundation

/// One history entry.
struct ImprovePlace: Equatable, Sendable {
    var tool: ToolId?
    /// The configuration folder ID, or `nil` until the inventory loads.
    var setup: String?
    /// The project ID, or `nil` when viewing the whole Mac.
    var project: String?
    /// The open session, or `nil` while viewing the list.
    var session: String?
    var page = ImproveSection.sessions
    var turn: UInt32?
    /// The suggestion expanded on the Suggestions or Results page. It stays expanded when the user returns.
    var suggestion: String?
    var look = ImproveLook()

    /// Keeps the page selected in the sidebar when the scope changes and clears targets from the old scope.
    mutating func clearTarget() {
        session = nil
        turn = nil
        suggestion = nil
        look = ImproveLook()
    }

    /// Discards the old folder ID and target when the client or folder source changes.
    mutating func forgetSetup() {
        setup = nil
        clearTarget()
    }

    /// Checks whether two places are the same regardless of page appearance.
    func leads(to other: Self) -> Bool {
        var other = other
        other.look = look
        return self == other
    }

    /// Updates the saved place to point to the surviving suggestion after a returned suggestion merges into another.
    mutating func replace(_ id: String, with kept: String) {
        if suggestion == id { suggestion = kept }
        look.replace(id, with: kept)
    }
}

/// The state of Suggestions and Results, including selected scopes, expanded content, filters, and the positions of
/// handled suggestions.
struct ImproveLook: Equatable, Sendable {
    /// The scope the user chose for a suggestion. It no longer applies if the suggestion moves to another project.
    private struct Choice: Equatable {
        let reach: Reach
        let project: String?
    }

    private var choices: [String: Choice] = [:]
    /// The expanded suggestion whose discussion occupies the side column.
    var discussion: String?
    /// Suggestions with all quotes expanded.
    var quoted = Set<String>()
    private(set) var filter: ResultKind?
    /// Suggestions already expanded automatically as the only item. They stay collapsed once the user collapses them.
    private var introduced = Set<String>()
    /// The order in which the page last listed the suggestions.
    private(set) var listed: [String] = []
    /// Suggestions handled on this page, kept in their original positions.
    private(set) var handled = Set<String>()
    /// Handled suggestions still awaiting results.
    private var pending = Set<String>()
    /// Suggestions that absorbed others when returned to Suggestions.
    private(set) var merged = Set<String>()

    /// Returns `nil` if the user hasn't made a choice yet.
    func reach(for item: Suggestion) -> Reach? {
        choices[item.id].flatMap { $0.project == item.project?.id ? $0.reach : nil }
    }

    mutating func choose(_ reach: Reach, for item: Suggestion) {
        choices[item.id] = Choice(reach: reach, project: item.project?.id)
    }

    /// Reserves a suggestion's position when handling starts. If a previous attempt succeeded, the suggestion stays in
    /// place even if this attempt fails.
    mutating func handle(_ id: String) {
        if discussion == id { discussion = nil }
        if handled.insert(id).inserted { pending.insert(id) }
    }

    /// Records the outcome. Suggestions that couldn't be handled return to normal ordering. A filter change made in the
    /// meantime stays in effect.
    mutating func finish(_ id: String, handled done: Bool) {
        if pending.remove(id) != nil, !done { handled.remove(id) }
    }

    /// Reorders the list for a different result filter without retaining handled suggestions.
    mutating func show(_ filter: ResultKind?) {
        self.filter = filter
        settle()
    }

    /// Stops holding handled suggestions in place.
    mutating func settle() {
        handled = []
        pending = []
        merged = []
    }

    /// Records the page's current order. Reserves a handled suggestion's position even if it's temporarily absent from
    /// `ids` because it may have just merged into another suggestion.
    mutating func list(_ ids: [String]) { listed = order(ids) }

    /// Returns the sole suggestion the first time it appears alone so the page can expand it.
    mutating func introduce(_ ids: [String]) -> String? {
        guard ids.count == 1, introduced.insert(ids[0]).inserted else { return nil }
        return ids[0]
    }

    fileprivate mutating func replace(_ id: String, with kept: String) {
        guard id != kept, let index = listed.firstIndex(of: id) else { return }
        listed[index] = kept
        listed = listed.enumerated().filter { $0.element != kept || $0.offset == index }.map(\.element)
        if handled.remove(id) != nil {
            handled.insert(kept)
            merged.insert(kept)
        }
    }

    /// Arranges `current` in backend order, keeping handled suggestions in place and using the latest content from
    /// `all`.
    func arrange(_ current: [Suggestion], from all: [Suggestion]) -> [Suggestion] {
        guard !handled.isEmpty else { return current }
        let latest = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return order(current.map(\.id)).compactMap { latest[$0] }
    }

    /// Keeps handled suggestions after their original predecessors and orders the rest according to `ids`.
    private func order(_ ids: [String]) -> [String] {
        let kept = handled.intersection(listed)
        guard !kept.isEmpty else { return ids }
        var rows = ids.filter { !kept.contains($0) }
        for (index, id) in listed.enumerated() where kept.contains(id) {
            let above = listed[..<index].reversed().lazy.compactMap { rows.firstIndex(of: $0) }.first
            rows.insert(id, at: above.map { $0 + 1 } ?? 0)
        }
        return rows
    }
}

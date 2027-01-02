// Applies the step kind filter and search results together, preserving record order in the timeline.
import Foundation

/// One row in a single column of groups and steps. The lazy list builds views on demand so sessions with thousands of
/// steps can scroll without laying out every row.
enum TimelineRow: Equatable, Identifiable {
    /// The date above the first group of each day in a session spanning several days.
    case day(Date, turn: UInt32)
    case turn(SessionTurn, open: Bool)
    case step(SessionStep)
    /// This group has `left` unread steps after the `loaded` steps already read. The next page loads when this row
    /// appears on screen.
    case more(turn: UInt32, loaded: Int, left: Int)
    /// Search lists only matching steps. Clicking this row shows all `count` steps in the group that pass the filter.
    case rest(turn: UInt32, count: Int)

    /// Identifies the same row across filter changes and additional reads so scroll positions and animations stay
    /// aligned.
    enum ID: Hashable {
        case day(Date, turn: UInt32)
        case turn(UInt32)
        case step(UInt32)
        case more(UInt32, Int)
        case rest(UInt32)
    }

    var id: ID {
        switch self {
        case .day(let day, let turn): .day(day, turn: turn)
        case .turn(let turn, _): .turn(turn.number)
        case .step(let step): .step(step.number)
        case .more(let turn, let loaded, _): .more(turn, loaded)
        case .rest(let turn, _): .rest(turn)
        }
    }

    /// Identifies the last row of each group, where the bottom of the card is drawn.
    static func ends(of rows: [TimelineRow]) -> Set<ID> {
        var ends = Set<ID>()
        for (index, row) in rows.enumerated() {
            if case .day = row { continue }
            switch index + 1 < rows.count ? rows[index + 1] : nil {
            case .step, .more, .rest: continue
            case .day, .turn, nil: ends.insert(row.id)
            }
        }
        return ends
    }
}

/// Checks for day changes one group at a time. Avoids repeated calendar queries for the same day to stay fast even with
/// thousands of groups.
private struct TimelineDays {
    let calendar: Calendar
    private var today: DateInterval?

    /// Timestamps can run backward, so dates are omitted only when all groups with timestamps fall on the same day.
    init?(_ calendar: Calendar, turns: [SessionTurn]) {
        let times = turns.lazy.compactMap(\.time)
        guard let first = times.first,
            let day = calendar.dateInterval(of: .day, for: Date(milliseconds: first)),
            times.contains(where: {
                let date = Date(milliseconds: $0)
                return date < day.start || date >= day.end
            })
        else { return nil }
        self.calendar = calendar
    }

    /// Returns the start of the day if it differs from the previous group's day. Groups without timestamps follow the
    /// previous group.
    mutating func next(_ milliseconds: Int64?) -> Date? {
        guard let milliseconds else { return nil }
        let date = Date(milliseconds: milliseconds)
        if let today, today.start <= date, date < today.end { return nil }
        today = calendar.dateInterval(of: .day, for: date)
        return today?.start
    }
}

/// Which content to show in the timeline.
enum TimelineFilter: Hashable, CaseIterable {
    case all, thinking, edits, commands, failures

    /// The step kind filter used by the core.
    var steps: StepFilter {
        switch self {
        case .all: .all
        case .thinking: .thinking
        case .edits: .edits
        case .commands: .commands
        case .failures: .failures
        }
    }

    /// The number of matching steps in a group.
    func count(in turn: SessionTurn) -> UInt32 {
        switch self {
        case .all: turn.steps
        case .thinking: turn.tally.thinking
        case .edits: turn.tally.edits
        case .commands: turn.tally.commands
        case .failures: turn.tally.failures
        }
    }
}

extension TimelineFilter {
    /// Builds timeline rows from the expanded groups in `open` and loaded steps in `steps`. During search, lists only
    /// matching steps except for groups in `whole`.
    func rows(
        turns: [SessionTurn], open: Set<UInt32>, steps: [UInt32: [SessionStep]], matches: [UInt32: SessionMatch]? = nil,
        whole: Set<UInt32> = [], calendar: Calendar = .current
    ) -> [TimelineRow] {
        var rows: [TimelineRow] = []
        var days = TimelineDays(calendar, turns: turns)
        for turn in turns where shows(turn) {
            if let matches, matches[turn.number] == nil { continue }
            if let day = days?.next(turn.time) { rows.append(.day(day, turn: turn.number)) }
            let expanded = open.contains(turn.number)
            rows.append(.turn(turn, open: expanded))
            guard expanded else { continue }
            let count = Int(count(in: turn))
            // When only the user's message matches, no steps match. Don't list unrelated steps.
            if let hits = matches?[turn.number]?.steps, !whole.contains(turn.number) {
                rows += hits.map(TimelineRow.step)
                if hits.count < count { rows.append(.rest(turn: turn.number, count: count)) }
                continue
            }
            let loaded = steps[turn.number] ?? []
            rows += loaded.map(TimelineRow.step)
            let left = count - loaded.count
            if left > 0 { rows.append(.more(turn: turn.number, loaded: loaded.count, left: left)) }
        }
        return rows
    }

    /// Whether this group contains anything that matches the filter.
    private func shows(_ turn: SessionTurn) -> Bool {
        switch self {
        case .all: true
        case .thinking, .edits, .commands, .failures: count(in: turn) > 0
        }
    }
}

extension Speaker {
    /// Checks whether the user wrote this message using the same rule the core uses to count user messages.
    var isUser: Bool {
        switch self {
        case .user, .interjection, .answer: true
        case .agent, .automatic, .unknown: false
        }
    }
}

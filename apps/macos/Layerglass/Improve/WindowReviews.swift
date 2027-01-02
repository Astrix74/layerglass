// The window keeps suggestions and reviews only for the current scope. Notifications that arrive during a read trigger
// just one more read, however many arrive.
import Foundation
import Observation

/// Uses a generation counter to distinguish visits when the user leaves a scope and returns to it.
struct ReviewReads {
    private(set) var place: ReviewPlace?
    private(set) var generation = 0
    private var requested = false

    /// Immediately invalidates results from reads in progress when the scope changes.
    mutating func show(_ next: ReviewPlace?) {
        guard next != place else { return }
        place = next
        generation += 1
        requested = next != nil
    }

    /// Records the change for the same read task to handle.
    mutating func refresh() { requested = place != nil }

    /// Takes the latest request. Waits for another notification before reading again.
    mutating func next() -> (ReviewPlace, Int)? {
        guard requested, let place else { return nil }
        requested = false
        return (place, generation)
    }
}

/// Review state for one window, displayed in the order the core returns it.
@MainActor @Observable
final class WindowReviews {
    let center: ReviewCenter
    private let visits: ImproveVisits
    /// The current scope.
    private var place: ReviewPlace?
    private(set) var state: ReviewState?
    private(set) var errors: [ReviewAction: String] = [:]
    /// The number of suggestions awaiting a decision for each session.
    private(set) var sessionCounts: [String: Int] = [:]
    /// Suggestions the latest review added or mentioned again. Clears when the scope changes.
    private(set) var found: [String: SuggestionMark] = [:]
    private var spans: [String: ReviewedSpan] = [:]
    @ObservationIgnored private var reads = ReviewReads()
    @ObservationIgnored private var reading: Task<Void, Never>?

    /// A final notification can arrive while the window is hidden. Skips reads for scopes the window no longer has
    /// access to.
    init(center: ReviewCenter, visits: ImproveVisits) {
        self.center = center
        self.visits = visits
        follow(self) { window in
            _ = window.center.version
            window.refresh()
        }
    }

    /// The sidebar and Suggestions count only pending suggestions.
    var pending: [Suggestion] { state?.suggestions.filter { $0.status == .open } ?? [] }

    /// Hides the old state until the new scope's content arrives.
    func show(_ place: ReviewPlace?) {
        guard place != reads.place else { return }
        reads.show(place)
        self.place = place
        state = nil
        sessionCounts = [:]
        found = [:]
        spans = [:]
        errors = [:]
        refresh()
    }

    /// Runs at most one read at a time per window. Stops as soon as there are no pending notifications.
    func refresh() {
        reads.refresh()
        guard reading == nil, reads.place != nil, center.improve != nil else { return }
        reading = Task {
            defer { reading = nil }
            while let improve = center.improve, let (place, generation) = reads.next() {
                let next = await Task.detached(priority: .userInitiated) { improve.state(place: place) }.value
                guard generation == reads.generation, improve === center.improve else { continue }
                if state != next {
                    errors = errors.filter { $0.key.applies(from: state, to: next) }
                    // Every progress update reaches this point. Skip the recount if the suggestions haven't changed.
                    if state?.suggestions != next.suggestions { sessionCounts = next.countsBySession }
                    if let marks = next.found(since: state) { found = marks }
                    if state?.reviewed != next.reviewed {
                        spans = Dictionary(uniqueKeysWithValues: next.reviewed.map { ($0.session, $0) })
                    }
                    state = next
                }
            }
        }
    }

    /// Replaces a suggestion as soon as the backend returns its new content, without waiting for the next read.
    func replace(_ suggestion: Suggestion) {
        guard let index = state?.suggestions.firstIndex(where: { $0.id == suggestion.id }) else { return }
        state?.suggestions[index] = suggestion
    }

    /// The action is still pending, so its button is temporarily disabled.
    func isWorking(_ action: ReviewAction) -> Bool { place.map { visits.isRunning(action, in: $0) } == true }

    /// Keeps a separate error message for each button. After success, waits for the new state before enabling the
    /// button again. Calls only `finished` if the scope changes or the module closes. Returns whether the action
    /// started.
    @discardableResult
    func perform<Value: Sendable>(
        _ action: ReviewAction,
        scheduleEnabled: Bool? = nil,
        work: @escaping @Sendable (Improve, ReviewPlace) throws -> Value,
        finished: @escaping (Result<Value, any Error>) -> Void = { _ in },
        success: @escaping (Value) -> Void = { _ in }
    ) -> Bool {
        guard let place, let improve = center.improve, visits.begin(action, in: place) else { return false }
        errors[action] = nil
        let generation = reads.generation
        let original = state
        center.submit { [self] in
            defer { visits.end(action, in: place) }
            // Skip the action if the module closed before its turn.
            guard !Task.isCancelled else { return finished(.failure(CancellationError())) }
            let clock = center.clock
            if scheduleEnabled == true { clock?.willEnable() }
            let result = await Task.detached(priority: .userInitiated) { Result { try work(improve, place) } }.value
            if let scheduleEnabled {
                clock?.saved(place, enabling: scheduleEnabled, success: (try? result.get()) != nil)
            }
            finished(result)
            guard improve === center.improve, reads.generation == generation else { return }
            switch result {
            case .success(let value):
                success(value)
                refresh()
                await reading?.value
            case .failure(ImproveError.SuggestionChanged):
                // Show the new content before explaining why the suggestion wasn't accepted.
                refresh()
                await reading?.value
                if reads.generation == generation { errors[action] = reviewError(ImproveError.SuggestionChanged, tool: place.tool) }
            case .failure(let error):
                if action.applies(from: original, to: state) { errors[action] = reviewError(error, tool: place.tool) }
            }
        }
        return true
    }
}

// MARK: - List

extension WindowReviews {
    /// The mark beside a suggestion awaiting a decision.
    func mark(of suggestion: String) -> SuggestionMark? { SuggestionMark.shown(found, of: suggestion, among: pending) }

    /// None of the listed sessions have been reviewed, and no review is in progress.
    func isNew(to sessions: [SessionSummary]) -> Bool {
        guard let state else { return false }
        return state.runs.isEmpty && state.suggestions.isEmpty && !sessions.contains { spans[$0.id] != nil }
    }

    /// The review covered the entire session, and nothing has been added since.
    func hasReviewed(_ session: SessionSummary) -> Bool {
        spans[session.id]?.covers(session) == true
    }
}

extension ReviewedSpan {
    /// Counts the session as fully reviewed only if the review missed no messages and nothing has been added since.
    func covers(_ session: SessionSummary) -> Bool {
        guard let through, let last = session.lastActive else { return false }
        return last <= through
    }
}

/// Distinguishes suggestions the completed review added from existing ones it mentioned again.
enum SuggestionMark: Sendable {
    case new, again

    var label: String {
        switch self {
        case .new: String(localized: "New suggestion")
        case .again: String(localized: "Just updated")
        }
    }

    /// Hides all marks when every listed suggestion is new in this review, since the marks can't distinguish older
    /// suggestions from newer ones.
    static func shown(_ found: [String: Self], of suggestion: String, among pending: [Suggestion]) -> Self? {
        pending.allSatisfy { found[$0.id] == .new } ? nil : found[suggestion]
    }
}

extension ReviewState {
    /// Returns the suggestions mentioned in the review that just finished, or an empty collection if it found no
    /// issues. Returns `nil` if no review has finished since the last read or this is the first read and there's
    /// nothing to compare against.
    func found(since old: ReviewState?) -> [String: SuggestionMark]? {
        guard let old, let latest, latest.id != old.latest?.id else { return nil }
        // Keep marks for resolved suggestions too so they reappear if the user returns them to Suggestions.
        let (again, new) = (latest.updated.map { ($0, SuggestionMark.again) }, latest.added.map { ($0, SuggestionMark.new) })
        return Dictionary(again + new) { $1 }
    }

    /// Counts only suggestions awaiting a decision. A suggestion counts once per session even if it quotes several
    /// messages from that session.
    var countsBySession: [String: Int] {
        var counts: [String: Int] = [:]
        for suggestion in suggestions where suggestion.status == .open {
            for id in Set(suggestion.quotes.map(\.session.id)) { counts[id, default: 0] += 1 }
        }
        return counts
    }
}

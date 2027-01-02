// One window's browsing history in Improve. Minimizing the window stops ImproveModel and restoring it creates a new
// one. Both share this history so it can record actions that finish in between.
import Observation

/// Back and forward history, reviews started from this window, and actions awaiting results.
@MainActor @Observable
final class ImproveVisits {
    var history: VisitHistory<ImprovePlace>
    /// The latest review started from the session list in each scope and the sessions selected at the time.
    private var sent: [ReviewPlace: (run: String, sessions: [String])] = [:]
    /// Sessions to reselect after a canceled review. The window picks them up when it returns to that scope.
    @ObservationIgnored private var returned: [ReviewPlace: [String]] = [:]
    /// Notifies the active view when sessions need to be reselected.
    @ObservationIgnored var didReturn: (() -> Void)?
    /// Unsent text in each suggestion's input field, preserved when the user leaves the page and returns.
    var unsent: [String: String] = [:]
    /// Actions awaiting results. The same action can't start twice, even after the user leaves the original scope or
    /// minimizes and restores the window.
    private var running = Set<RunningAction>()

    /// Starts a new history at the session list for `tool`.
    init(tool: ToolId?) { history = VisitHistory(ImprovePlace(tool: tool), capacity: 100) }

    /// Registers an action about to start and returns false if it's already running. Each successful registration
    /// requires a matching call to `end`.
    func begin(_ action: ReviewAction, in place: ReviewPlace) -> Bool { running.insert(RunningAction(action, in: place)).inserted }

    func end(_ action: ReviewAction, in place: ReviewPlace) { running.remove(RunningAction(action, in: place)) }

    func isRunning(_ action: ReviewAction, in place: ReviewPlace) -> Bool { running.contains(RunningAction(action, in: place)) }

    /// Clears the field of `suggestion` once its text is sent, unless the user has changed the text since.
    func sent(_ text: String, about suggestion: String) {
        if unsent[suggestion] == text { unsent[suggestion] = nil }
    }

    /// Records the end of an action on a suggestion. If the action failed, releases the suggestion's position where the
    /// action began.
    func finish(_ suggestion: String, handled: Bool) {
        history.updateAll { $0.look.finish(suggestion, handled: handled) }
    }

    /// Replaces a returned suggestion everywhere with the one it merged into.
    func replace(_ suggestion: String, with kept: String) {
        if kept != suggestion { history.updateAll { $0.replace(suggestion, with: kept) } }
    }

    /// Records a review started from the session list at `place`.
    func sent(_ run: String, of sessions: [String], in place: ReviewPlace) { sent[place] = (run, sessions) }

    /// Checks whether this was the latest review started from the session list at `place`.
    func hasSent(_ run: String, in place: ReviewPlace) -> Bool { sent[place]?.run == run }

    /// Restores the selected sessions after cancellation if the review started from this window's list. The user likely
    /// wants to change the selection before trying again.
    func cancelled(_ run: String, in place: ReviewPlace) {
        guard let last = sent[place], last.run == run else { return }
        sent[place] = nil
        returned[place] = last.sessions
        didReturn?()
    }

    /// Returns the sessions to reselect at `place` and removes them so they can be retrieved only once.
    func takeReturned(in place: ReviewPlace) -> [String] { returned.removeValue(forKey: place) ?? [] }
}

/// An action in progress. Suggestions and reviews keep their identity across scopes. Starting a review and configuring
/// automatic reviews are tracked separately for each scope.
private struct RunningAction: Hashable {
    let action: ReviewAction
    let place: ReviewPlace?

    init(_ action: ReviewAction, in place: ReviewPlace) {
        self.action = action
        self.place =
            switch action {
            case .review, .schedule: place
            case .run, .dismiss, .suggestion, .dialogue: nil
            }
    }
}

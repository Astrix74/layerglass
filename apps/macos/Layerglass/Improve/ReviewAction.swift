// Associates each action with the control that started it. Suggestions and Results show failures that occur after the
// tool starts working.
import SwiftUI

/// Identifies a pending action and its failure message within the window.
enum ReviewAction: Hashable {
    case review(String?)
    case schedule
    case run(String)
    case dismiss(String)
    case suggestion(String)
    /// Discusses a suggestion with the tool or revises its draft.
    case dialogue(String)

    /// Another window may have handled the same item first. The original failure message applies only to the original
    /// state.
    func applies(from previous: ReviewState?, to current: ReviewState?) -> Bool {
        switch self {
        case .review: return true
        case .schedule: return previous?.schedule == current?.schedule && previous?.covered == current?.covered
        case .run(let id), .dismiss(let id):
            guard let run = previous?.runs.first(where: { $0.id == id }) else { return false }
            return current?.runs.contains(run) == true
        case .suggestion(let id):
            guard let old = previous?.suggestions.first(where: { $0.id == id }),
                let new = current?.suggestions.first(where: { $0.id == id })
            else { return false }
            return old.updated == new.updated && old.status.label == new.status.label
        case .dialogue(let id):
            guard let old = previous?.suggestions.first(where: { $0.id == id }),
                let new = current?.suggestions.first(where: { $0.id == id })
            else { return false }
            return old.revision == new.revision && old.turns.count == new.turns.count && new.status == .open
        }
    }
}

extension SessionProblem {
    /// Uses the same explanation for a session read failure during review as when opening the session.
    var sentence: String {
        let error: LayerglassError =
            switch self {
            case .gone: .SessionGone
            case .databaseBusy: .SessionDatabaseBusy
            case .databaseTooLarge: .SessionDatabaseTooLarge
            case .recordsUnreadable: .SessionRecordsUnreadable
            case .copyFailed(let detail): .SessionCopyFailed(detail: detail)
            case .notText(let path): .NotText(path: path)
            case .directoryUnavailable(let path): .DirectoryUnavailable(path: path)
            case .fileChanged(let path): .FileChanged(path: path)
            }
        return error.sentence
    }
}

extension ReviewFailure {
    /// A failed session read has no tool output.
    init(problem: SessionProblem) {
        message = problem.sentence
    }
}

/// The reason an action couldn't start.
func reviewError(_ error: any Error, tool: ToolId? = nil) -> String {
    guard let reason = error as? ImproveError else { return errorSentence(error) }
    let name = tool?.name ?? String(localized: "Tool")
    return switch reason {
    case .Busy: String(localized: "Wait for \(name) to finish reviewing or making changes.")
    case .NothingToReview: String(localized: "There are no user messages to review in these sessions.")
    case .NoProgram: String(localized: "Couldn’t find the command-line program for \(name).")
    case .Session(let problem): problem.sentence
    case .Gone: String(localized: "This item is no longer available in this scope.")
    case .DatabaseDamaged: String(localized: "The review database is damaged.")
    case .DatabaseTooNew(let version): String(localized: "Update Layerglass to open review database version \(version).")
    case .DatabaseLock(let detail): String(localized: "Couldn’t lock the review database: \(detail)")
    case .UndoFirst: String(localized: "The last change didn’t finish. Deal with what it left behind first.")
    case .SuggestionChanged: String(localized: "This suggestion was just updated. Check it before you accept it.")
    case .FileChanged(let path): String(localized: "\(path) changed again. Check the file before trying again.")
    case .CannotUndo(let path, let detail): String(localized: "Couldn’t undo changes to \(path): \(detail)")
    case .InvalidSchedule: String(localized: "Choose a valid time for automatic review.")
    case .CantSave(let detail): LayerglassError.CantSave(detail: detail).sentence
    }
}

extension ImproveModel {
    /// Viewing records and running reviews are independent capabilities.
    var canReview: Bool {
        guard let tool = listing.source?.tool else { return false }
        return runsReviews(tool: tool)
    }

    /// Reports whether the tool is actually running because the backend may still be cleaning up the process after
    /// cancellation.
    var reviewBusy: Bool { reviews.state?.reviewing == true }

    /// Uses the same authorization to enable the button and to check access before submission.
    var readyToReview: Bool { !reviewBusy && reviews.state != nil && listing.authorized != nil }

    /// Reads sessions and starts the review in the background. Clears the selection and navigates only after a
    /// successful start. Stays on the original page on error.
    func review(_ ids: [String], from action: ReviewAction) {
        guard !reviewBusy, reviews.state != nil, let found = listing.authorized, let scope = listing.source, let snapshot else { return }
        let origin = self.place
        reviews.perform(action) { improve, scope in
            try improve.review(snapshot: snapshot, found: found, place: scope, sessions: ids)
        } finished: { [visits] result in
            if action == .review(nil), let run = try? result.get() { visits.sent(run, of: ids, in: scope) }
        } success: { [weak self] _ in
            guard let self, !retired else { return }
            if action == .review(nil) { listing.selected.subtract(ids) }
            if self.place.leads(to: origin) { show(.suggestions) }
        }
    }

    /// Stops a review and reselects the original sessions if it started from this window's list. A review that already
    /// finished before the click doesn't count as canceled.
    func cancel(_ run: ReviewRun) {
        reviews.perform(.dismiss(run.id)) { [id = run.id] improve, _ in
            improve.dismiss(run: id)
        } finished: { [visits] result in
            if (try? result.get()) == true { visits.cancelled(run.id, in: run.place) }
        }
    }
}

extension ImproveModel {
    /// Whether a review can start now for the open `session`, or for the sessions selected in the list if the argument
    /// is `nil`.
    fileprivate func canStart(_ session: String?) -> Bool {
        readyToReview && !reviews.isWorking(.review(session)) && (session != nil || !listing.selected.isEmpty)
    }

    /// Reviews the open `session` or the sessions selected in the list.
    fileprivate func review(_ session: String?) {
        let ids = session.map { [$0] } ?? listing.rows.map(\.id).filter(listing.selected.contains)
        review(ids, from: .review(session))
    }
}

/// The bottom of the list and the upper right of a single session share the same review button and explanation when
/// it's disabled.
struct ReviewButton: View {
    @Environment(ImproveModel.self) private var model
    var session: String?

    var body: some View {
        let reviews = model.reviews
        let action = ReviewAction.review(session)
        let reason =
            model.reviewBusy && !reviews.isWorking(action)
            ? model.place.tool.map { reviewError(ImproveError.Busy, tool: $0) } : nil
        VStack(alignment: .trailing, spacing: Layout.tightSpacing) {
            Button("Review") { model.review(session) }
                .controlSize(.large)
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier(session == nil ? "sessions:review" : "session:review")
                .disabled(!model.canStart(session))
            if let reason = reason ?? reviews.errors[action] ?? reviews.center.problem {
                Text(verbatim: reason).font(.callout).foregroundStyle(.supportingText)
            }
        }
    }
}

/// Starts a review with ⌘↩. Attaches to the entire page so it works even when the button scrolls out of view. Avoids
/// the system `keyboardShortcut` because it would also fire while the toolbar popover is open.
struct ReviewKeys: View {
    var session: String?
    @Environment(ImproveModel.self) private var model
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        // Disable this page when another page or the detail column covers it.
        if enabled, model.canStart(session) {
            SessionKeys { event in
                guard event.modifierFlags.intersection([.shift, .option, .command, .control]) == .command,
                    event.charactersIgnoringModifiers == "\r"
                else { return false }
                model.review(session)
                return true
            }
        }
    }
}

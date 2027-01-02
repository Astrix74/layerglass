// Failure messages for reviews and edits. The tool's own error appears on a separate line. Quota reset times and
// explanations for making no changes retain the tool's exact wording.
import SwiftUI

/// The reason and additional details shown when a review or edit fails.
struct ReviewFailure: Equatable {
    let message: String
    var diagnostic: String?

    /// Uses different timeouts for reviews and edits. Canceling a review leaves no failure record.
    init(reason: FailureReason, detail: String, tool: ToolId, changing: Bool) {
        let text = detail.trimmingCharacters(in: .whitespacesAndNewlines)
        switch reason {
        case .signedOut:
            message = Self.signIn(tool.name, method: agentLogin(tool: tool))
        case .limitReached:
            let limit = String(localized: "\(tool.name) has reached its usage limit.")
            message = text.isEmpty ? limit : "\(limit) \(text)"
        case .offline:
            message = String(
                localized: "Couldn’t reach the model service for \(tool.name). Check your connection and try again."
            )
            if !text.isEmpty { diagnostic = text }
        case .notFound:
            message = reviewError(ImproveError.NoProgram, tool: tool)
        case .timedOut:
            message =
                changing
                ? String(localized: "The change didn’t finish within 15 minutes.")
                : String(localized: "The review didn’t finish within 30 minutes.")
        case .unreadable:
            message = String(localized: "\(tool.name) didn’t reply in the required format.")
        case .nothingToChange:
            message = text.isEmpty ? String(localized: "\(tool.name) didn’t change any files.") : text
        case .cancelled:
            message = changing ? String(localized: "You stopped this change.") : ""
        case .interrupted:
            message = String(localized: "This task was still running when Layerglass quit or Improve was turned off.")
        case .other where text.isEmpty:
            message = String(localized: "\(tool.name) didn’t finish.")
        case .other:
            message = String(localized: "\(tool.name) reported an error:")
            diagnostic = text
        }
    }

    /// Uses the sign-in method registered by the tool. Commands appear only as guidance and never run in the app.
    static func signIn(_ name: String, method: LoginMethod?) -> String {
        switch method {
        case .terminal(let command):
            String(localized: "\(name) isn’t signed in. Run \(command) in Terminal to sign in, then try again.")
        case .openApp:
            String(localized: "Open \(name) and sign in, then try again.")
        case nil:
            String(localized: "Sign in to \(name), then try again.")
        }
    }
}

/// Uses different fonts for the error explanation and the tool's original text.
struct FailureText: View {
    let failure: ReviewFailure

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            Text(verbatim: failure.message)
            if let diagnostic = failure.diagnostic {
                Text(verbatim: diagnostic).font(.callout.monospaced()).textSelection(.enabled)
            }
        }
    }
}

extension ReviewRun {
    /// Identifies a batch by the first session's title and time. Automatic reviews show the time range checked. If no
    /// sessions were retrieved, shows only the time.
    var batch: String {
        let style = Date.FormatStyle.dateTime.month().day().hour().minute()
        let time =
            window.map { window in
                let from = Date(milliseconds: window.after)
                return (from..<max(from, Date(milliseconds: window.through))).formatted(.interval.month().day().hour().minute())
            } ?? Date(milliseconds: started).formatted(style)
        guard let first = sessions.first.map({ sessionName($0.title) }) else { return time }
        let others = sessions.count - 1
        return "\(others > 0 ? String(localized: "\(first) and \(others) more sessions") : first) · \(time)"
    }

    /// All session titles, one per line. The `batch` label names only the first session. Hovering reveals the full
    /// list.
    var titles: String { sessions.map { sessionName($0.title) }.joined(separator: "\n") }
}

/// A review at the top of Suggestions, with the session count in its title.
enum RunMessage: Equatable {
    case progress(String, String?)
    case failure(String, ReviewFailure)
    case nothing(String)

    /// Hides canceled reviews and allows retries only for failures.
    init?(_ run: ReviewRun) {
        switch run.state {
        case .running(let step):
            // An automatic review first looks for sessions with new content, so the session count isn't known yet.
            self = .progress(
                run.sessions.isEmpty
                    ? String(localized: "\(run.place.tool.name) is starting the automatic review")
                    : String(localized: "\(run.place.tool.name) is reviewing \(run.sessions.count) sessions"), step?.text)
        case .sessionFailed(let problem):
            self = .failure(String(localized: "The automatic review didn’t finish"), ReviewFailure(problem: problem))
        case .failed(.cancelled, _):
            return nil
        case .failed(let reason, let detail):
            self = .failure(
                run.automatic
                    ? String(localized: "The automatic review didn’t finish")
                    : String(localized: "The review of \(run.sessions.count) sessions didn’t finish"),
                ReviewFailure(reason: reason, detail: detail, tool: run.place.tool, changing: false))
        case .nothingFound:
            self = .nothing(String(localized: "Nothing needs changing in these \(run.sessions.count) sessions."))
        }
    }
}

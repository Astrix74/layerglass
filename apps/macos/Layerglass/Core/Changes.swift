// Stores file change indicators and window notices and controls how long each stays visible.
import Foundation
import Observation

/// A one-sentence notice at the bottom of the window.
struct Notice: Equatable {
    /// The message to display.
    let text: String
    /// Whether the notice reports a failure. Failures use a warning icon and stay visible longer.
    let isProblem: Bool
}

/// Tracks recent changes.
@MainActor
@Observable
final class Changes {
    private(set) var flashed: Set<String> = []
    private(set) var notice: Notice?
    /// Waits before clearing the row highlight. Another change restarts the delay.
    private var dimming: Task<Void, Never>?
    /// Waits to hide the notice. A new message restarts the delay.
    private var hiding: Task<Void, Never>?

    /// Briefly highlights rows affected by `change` and names the changed file at the bottom. Does nothing if the
    /// visible items haven't changed and there's no file to report. This avoids interrupting users when a tool rewrites
    /// its own records.
    func show(_ change: ReportChange) {
        guard let first = change.named.first else { return }
        flashed = Set(change.flash)
        dimming?.cancel()
        dimming = Task {
            try? await Task.sleep(for: .seconds(Motion.flashHoldSeconds))
            guard !Task.isCancelled else { return }
            flashed = []
        }
        say(
            change.named.count == 1
                ? String(localized: "\(first.path) changed; read again")
                : String(localized: "\(first.path) and others changed, \(change.named.count) files; read again"))
    }

    /// Shows `text` at the bottom for a short time. Uses `isProblem` to indicate a failure.
    func say(_ text: String, isProblem: Bool = false) {
        notice = Notice(text: text, isProblem: isProblem)
        hiding?.cancel()
        hiding = Task {
            try? await Task.sleep(for: .seconds(isProblem ? Motion.problemToastSeconds : Motion.toastSeconds))
            guard !Task.isCancelled else { return }
            notice = nil
        }
    }
}

// The timer must be restored at the next launch even if the app exits during a schedule save. Attempt records live only
// in the current app process.
import Foundation

/// Several windows can enable schedules concurrently. A startup flag that wasn't previously set can be removed only if
/// the last pending attempt fails.
struct ScheduleStartup {
    var hasPlans: Bool
    private var enabling = 0
    var enabled: Bool { hasPlans || enabling > 0 }

    /// Starts with the previous startup flag and checks it against the database after the first read.
    init(hasPlans: Bool) { self.hasPlans = hasPlans }

    /// Sets the flag before submission so quitting immediately after a save won't prevent the schedule from starting
    /// next time.
    mutating func begin() { enabling += 1 }

    /// Restores the original flag on failure without affecting schedules being enabled in other windows.
    mutating func finish(success: Bool) {
        enabling -= 1
        if success { hasPlans = true }
    }
}

/// Attempts each due time once per scope. Retries busy tools in five minutes.
struct ScheduledReviews {
    /// Whether the backend registered this run, the tool was busy, or preparation failed.
    enum Outcome { case submitted, busy, failed }

    /// Reserves the due time while waiting for the backend. Confirmation that there's no new material also counts as a
    /// submission.
    private enum Attempt { case preparing, submitted, failed }

    private var attempted: [ReviewPlace: [Date: Attempt]] = [:]
    private var versions: [ReviewPlace: Int] = [:]
    private(set) var retry: [ReviewPlace: (due: Date, after: Date)] = [:]

    /// Editing or disabling a schedule invalidates results still in preparation for that scope.
    mutating func changed(_ place: ReviewPlace) {
        versions[place, default: 0] += 1
        attempted[place] = attempted[place]?.filter { $0.value != .failed }
        retry[place] = nil
    }

    /// Allows the scheduler to catch up on unregistered runs when reenabled. For tasks still in preparation, only the
    /// backend's response can confirm registration.
    mutating func stop() {
        for place in attempted.keys { changed(place) }
    }

    /// Returns the schedule version for this attempt. Repeated wake events can't trigger an early retry or rescan the
    /// same records.
    mutating func begin(_ place: ReviewPlace, due: Date, now: Date) -> Int? {
        if let pending = retry[place], pending.due == due, pending.after > now { return nil }
        retry[place] = nil
        guard attempted[place]?[due] == nil else { return nil }
        attempted[place, default: [:]][due] = .preparing
        return versions[place, default: 0]
    }

    /// If the schedule changed, only a registered run claims the due time. Otherwise, an ordinary failure still counts
    /// as an attempt.
    mutating func finish(_ place: ReviewPlace, due: Date, version: Int, outcome: Outcome, now: Date) -> Bool {
        let current = versions[place, default: 0] == version
        switch outcome {
        case .submitted:
            attempted[place]?[due] = .submitted
        case .failed:
            attempted[place]?[due] = current ? .failed : nil
        case .busy:
            attempted[place]?[due] = nil
            if current { retry[place] = (due, now.addingTimeInterval(5 * 60)) }
        }
        return current
    }
}

extension PlannedReview {
    /// Specifies only the client selected when the schedule was enabled. If that installation is gone, the core chooses
    /// the default installation in normal discovery order.
    var clients: [ToolId: String] { client.map { [place.tool: $0] } ?? [:] }
}

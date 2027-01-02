// The app sets a single timer for the next automatic review. It recalculates on wake, clock or time zone changes, and
// schedule edits.
import AppKit
import Combine

/// The backend stores schedules. Preferences record only whether the app needs to open the review database at startup.
@MainActor
final class ReviewClock {
    private static let enabledKey = "HasAutomaticReviews"
    private var timer: Timer?
    private var events: AnyCancellable?
    private var checking: Task<Void, Never>?
    private var again = false
    private var startup = ScheduleStartup(hasPlans: ReviewClock.enabled)
    private weak var center: ReviewCenter?

    /// Users who have never enabled automatic reviews don't need the database opened until they enter the module.
    static var enabled: Bool { UserDefaults.standard.bool(forKey: enabledKey) }

    /// Checks for missed schedules on the first connection to the review backend.
    init(center: ReviewCenter) {
        self.center = center
        check()
    }

    /// Sets the startup flag before sending the save request so a schedule survives even if the module closes
    /// immediately after the write.
    func willEnable() {
        startup.begin()
        persist()
    }

    /// Confirms or rolls back the flag even if the backend reports the result after the module closes.
    func saved(_ place: ReviewPlace, enabling: Bool, success: Bool) {
        if enabling {
            startup.finish(success: success)
            persist()
        }
        guard success, let center else { return }
        center.attempts.changed(place)
        center.scheduleProblems[place] = nil
        check()
    }

    /// Writes to system preferences only when the flag changes.
    private func persist() {
        if Self.enabled != startup.enabled { UserDefaults.standard.set(startup.enabled, forKey: Self.enabledKey) }
    }

    /// Stops listening for wake and time changes when Improve is disabled.
    func stop() -> Task<Void, Never>? {
        let pending = checking
        timer?.invalidate()
        timer = nil
        events = nil
        checking?.cancel()
        checking = nil
        center?.attempts.stop()
        center = nil
        return pending
    }

    /// Reads schedules and runs missed reviews in sequence. Changes during that time trigger just one recheck.
    private func check() {
        timer?.invalidate()
        timer = nil
        guard checking == nil else {
            again = true
            return
        }
        checking = Task {
            defer { checking = nil }
            repeat {
                again = false
                guard let center, let improve = center.improve, let core = center.core else { return }
                let planned = await Task.detached(priority: .utility) { improve.planned() }.value
                guard !Task.isCancelled else { return }
                if again { continue }
                startup.hasPlans = !planned.isEmpty
                persist()
                guard !planned.isEmpty else {
                    events = nil
                    return
                }
                listen()
                var nearest = Date.distantFuture
                var calendar = Calendar(identifier: .gregorian)
                calendar.timeZone = .current
                for plan in planned {
                    if again || Task.isCancelled { break }
                    let now = Date.now
                    let dates = ReviewDates(schedule: plan.schedule, last: Date(milliseconds: plan.last), now: now, calendar: calendar)
                    nearest = min(nearest, dates.next)
                    guard let due = dates.due else { continue }
                    if let version = center.attempts.begin(plan.place, due: due, now: now) {
                        await run(plan, due: due, version: version, center: center, core: core, improve: improve)
                    }
                    if let retry = center.attempts.retry[plan.place]?.after { nearest = min(nearest, retry) }
                }
                if !again, !Task.isCancelled { wait(until: nearest) }
            } while again && !Task.isCancelled
        }
    }

    /// Rescans even with all windows closed. Uses a temporary core for a specific client and the app's core otherwise.
    /// Retries in five minutes only if the tool is busy.
    private func run(_ plan: PlannedReview, due: Date, version: Int, center: ReviewCenter, core: Core, improve: Improve) async {
        let place = plan.place
        let result = await Task.detached(priority: .utility) {
            Result { () throws -> Void in
                if improve.state(place: place).reviewing { throw ImproveError.Busy }
                let window: Core? = if plan.client == nil { nil } else { try Core(volumes: mountedVolumesForApp(), clients: plan.clients) }
                defer {
                    window?.retire()
                    window?.finishWatching()
                }
                let snapshot = try (window ?? core).scan()
                let started = Int64(Date.now.timeIntervalSince1970 * 1000)
                do {
                    _ = try improve.reviewPlanned(snapshot: snapshot, plan: plan)
                } catch ImproveError.Busy {
                    throw ImproveError.Busy
                } catch {
                    // If the backend already recorded a failure the user can retry, avoid repeating the same
                    // explanation above it.
                    if improve.state(place: place).runs.contains(where: { $0.automatic && $0.started >= started }) { return }
                    throw error
                }
            }
        }.value
        let outcome: ScheduledReviews.Outcome =
            switch result {
            case .success: .submitted
            case .failure(ImproveError.Busy): .busy
            case .failure: .failed
            }
        guard center.attempts.finish(place, due: due, version: version, outcome: outcome, now: .now),
            !Task.isCancelled, center.improve === improve
        else { return }
        if case .failure(let error) = result, outcome == .failed {
            center.scheduleProblems[place] = reviewError(error, tool: place.tool)
        } else {
            center.scheduleProblems[place] = nil
        }
    }

    /// The app's notification center reports system clock and time zone changes. The workspace reports wake events.
    private func listen() {
        guard events == nil else { return }
        let application = NotificationCenter.default
        events = NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didWakeNotification)
            .merge(with: application.publisher(for: .NSSystemClockDidChange), application.publisher(for: .NSSystemTimeZoneDidChange))
            .sink { [weak self] _ in Task { @MainActor in self?.check() } }
    }

    /// Uses an absolute time and a one-shot timer. Recalculates the next scheduled hour after the timer fires.
    private func wait(until date: Date) {
        let timer = Timer(fire: date, interval: 0, repeats: false) { [weak self] _ in
            Task { @MainActor in self?.check() }
        }
        self.timer = timer
        RunLoop.main.add(timer, forMode: .common)
    }
}

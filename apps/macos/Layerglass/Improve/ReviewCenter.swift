// Reviews belong to the app. Closing a window ends only that window's browsing session. Disabling the module or
// quitting the app ends all tasks.
import Foundation
import Observation

/// Manages the app's own core and review backend. Each window observes only the version number and reads its own
/// current scope.
@MainActor @Observable
final class ReviewCenter {
    private(set) var version = 0
    /// Counts suggestions awaiting a decision across all tools and projects, grouped by tool and setup.
    private(set) var pending: [PendingCount] = []
    var scheduleProblems: [ReviewPlace: String] = [:]
    @ObservationIgnored var attempts = ScheduledReviews()
    @ObservationIgnored private(set) var clock: ReviewClock?
    private(set) var problem: String?
    @ObservationIgnored private(set) var core: Core?
    @ObservationIgnored private(set) var improve: Improve?
    @ObservationIgnored private var opening: Task<Void, Never>?
    @ObservationIgnored private var stopping: Task<Void, Never>?
    @ObservationIgnored private var operations: [UUID: Task<Void, Never>] = [:]

    /// Once connected to the backend, always waits for shutdown because hidden tasks may still be exiting after
    /// cancellation.
    var needsStop: Bool { improve != nil || opening != nil || stopping != nil || !operations.isEmpty }

    /// The initiating window can close first. Stopping the module still waits for dispatched actions to finish. Each
    /// queued `action` checks `Task.isCancelled` to handle its own cleanup.
    func submit(_ action: @escaping @MainActor () async -> Void) {
        let id = UUID()
        operations[id] = Task {
            defer { operations[id] = nil }
            await action()
        }
    }

    /// Resumes the backend only for enabled schedules after the first screen draws or the module is enabled again.
    func resumeSchedules() {
        if ReviewClock.enabled { start() }
    }

    /// Connects to the database in the background on first open. Creates only one connection even when several windows
    /// open at once.
    func start() {
        guard !UnitTestHost.active, opening == nil, improve == nil else { return }
        problem = nil
        let listener = ReviewNotice(self)
        opening = Task { [stopping] in
            await stopping?.value
            guard !Task.isCancelled else { return }
            let result = await Task.detached(priority: .userInitiated) {
                Result {
                    let core = try Core(volumes: mountedVolumesForApp(), clients: [:])
                    let improve = try core.improve()
                    improve.listen(listener: listener)
                    return (core, improve)
                }
            }.value
            guard !Task.isCancelled else {
                if case .success(let (core, improve)) = result {
                    await Task.detached {
                        improve.stop()
                        core.finishWatching()
                    }.value
                }
                return
            }
            opening = nil
            switch result {
            case .success(let pair):
                (core, improve) = pair
                clock = ReviewClock(center: self)
                changed()
            case .failure(let error):
                problem = reviewError(error)
            }
        }
    }

    /// Updates pending counts and signals windows to read again by incrementing the version on the main thread.
    fileprivate func changed() {
        guard let improve else { return }
        version += 1
        pending = improve.pending()
    }

    /// Cuts off window access immediately, stops the tool in the background, and waits for all dispatched actions to
    /// finish. The next open waits for this to complete.
    @discardableResult
    func stop() -> Task<Void, Never>? {
        guard improve != nil || opening != nil || !operations.isEmpty else { return stopping }
        let scheduled = clock?.stop()
        clock = nil
        scheduleProblems = [:]
        opening?.cancel()
        let submitted = Array(operations.values)
        for task in submitted { task.cancel() }
        operations = [:]
        let closed = Task.detached(priority: .userInitiated) { [core, improve, stopping] in
            await stopping?.value
            core?.retire()
            improve?.stop()
            core?.finishWatching()
        }
        stopping = Task { [opening] in
            await closed.value
            await opening?.value
            await scheduled?.value
            for operation in submitted { await operation.value }
        }
        opening = nil
        core = nil
        improve = nil
        problem = nil
        pending = []
        return stopping
    }
}

/// Rust owns the listener, which holds only a weak reference to the app's review center.
private final class ReviewNotice: ImproveListener {
    private weak let center: ReviewCenter?

    /// Stores the recipient of notifications.
    init(_ center: ReviewCenter) { self.center = center }

    /// Notifications can arrive on any thread.
    func changed() {
        Task { @MainActor [weak center] in center?.changed() }
    }
}

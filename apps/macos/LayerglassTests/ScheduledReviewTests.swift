import Foundation
import Testing

@testable import Layerglass

struct ScheduledReviewTests {
    private let place = ReviewSample.place
    private let due = Date(timeIntervalSince1970: 1_798_372_800)

    @Test func eachPlanRestoresOnlyTheClientChosenForItsTool() {
        var plan = PlannedReview(place: place, schedule: Schedule(hour: 22, weekday: nil), last: 0, client: "second")
        #expect(plan.clients == [.claudeCode: "second"])
        plan.client = nil
        #expect(plan.clients.isEmpty)
    }

    @Test func theStartupFlagIsSetBeforeSavingAndSurvivesConcurrentEnables() {
        var startup = ScheduleStartup(hasPlans: false)
        startup.begin()
        #expect(startup.enabled)
        startup.begin()
        startup.hasPlans = false
        startup.finish(success: false)
        #expect(startup.enabled)
        startup.finish(success: false)
        #expect(!startup.enabled)
        startup.begin()
        startup.finish(success: true)
        startup.begin()
        startup.finish(success: false)
        #expect(startup.enabled)
    }

    @Test func failuresAreNotReplayedOnWakeOrWhenTheClockMovesBack() throws {
        var attempts = ScheduledReviews()
        let first = attempts.begin(place, due: due, now: due)
        let version = try #require(first)
        let current = attempts.finish(place, due: due, version: version, outcome: .failed, now: due)
        #expect(current && attempts.retry.isEmpty)
        let wake = attempts.begin(place, due: due, now: due.addingTimeInterval(600))
        #expect(wake == nil)
        let tomorrow = due.addingTimeInterval(86_400)
        let next = attempts.begin(place, due: tomorrow, now: tomorrow)
        let repeated = attempts.begin(place, due: due, now: due)
        #expect(next != nil && repeated == nil)
        let other = ReviewPlace(tool: .claudeCode, setup: "work", project: "other")
        let separate = attempts.begin(other, due: due, now: due)
        #expect(separate != nil)
    }

    @Test func aBusyToolWaitsFiveMinutesAndRetriesTheSameOccurrence() throws {
        var attempts = ScheduledReviews()
        let first = attempts.begin(place, due: due, now: due)
        let version = try #require(first)
        let current = attempts.finish(place, due: due, version: version, outcome: .busy, now: due)
        #expect(current && attempts.retry[place]?.after == due.addingTimeInterval(300))
        let early = attempts.begin(place, due: due, now: due.addingTimeInterval(299))
        let retry = attempts.begin(place, due: due, now: due.addingTimeInterval(300))
        #expect(early == nil && retry == version && attempts.retry.isEmpty)
    }

    @Test func aBusyRetryInTheFutureCannotBlockTheCorrectedClock() throws {
        var attempts = ScheduledReviews()
        let future = due.addingTimeInterval(3 * 86_400)
        let first = attempts.begin(place, due: future, now: future)
        let version = try #require(first)
        _ = attempts.finish(place, due: future, version: version, outcome: .busy, now: future)
        let corrected = attempts.begin(place, due: due, now: due)
        #expect(corrected != nil && attempts.retry.isEmpty)
    }

    @Test func disablingDuringAScanDiscardsBothErrorsAndBusyRetries() throws {
        for outcome in [ScheduledReviews.Outcome.busy, .failed] {
            var attempts = ScheduledReviews()
            let first = attempts.begin(place, due: due, now: due)
            let version = try #require(first)
            attempts.changed(place)
            let current = attempts.finish(place, due: due, version: version, outcome: outcome, now: due)
            #expect(!current && attempts.retry.isEmpty)
        }
    }

    @Test func aScanThatFailsAfterTheClientChangesDoesNotUseTheNewAttempt() throws {
        var attempts = ScheduledReviews()
        let first = attempts.begin(place, due: due, now: due)
        let old = try #require(first)
        attempts.changed(place)
        let current = attempts.finish(place, due: due, version: old, outcome: .failed, now: due)
        #expect(!current && attempts.retry.isEmpty)
        let next = attempts.begin(place, due: due, now: due)
        #expect(next != nil)
    }

    @Test func changingClientsAfterAnUnregisteredFailureReleasesOnlyThatOccurrence() throws {
        var attempts = ScheduledReviews()
        let yesterday = due.addingTimeInterval(-86_400)
        let previous = attempts.begin(place, due: yesterday, now: yesterday)
        let version = try #require(previous)
        _ = attempts.finish(place, due: yesterday, version: version, outcome: .submitted, now: yesterday)
        let first = attempts.begin(place, due: due, now: due)
        #expect(first == version)
        _ = attempts.finish(place, due: due, version: version, outcome: .failed, now: due)
        let repeated = attempts.begin(place, due: due, now: due)
        #expect(repeated == nil)
        attempts.changed(place)
        let submitted = attempts.begin(place, due: yesterday, now: due)
        let next = attempts.begin(place, due: due, now: due)
        #expect(submitted == nil && next != nil && next != version)
    }

    @MainActor @Test func reEnablingAfterShutdownOnlyRetriesUnregisteredFailures() throws {
        for beforeStop in [true, false] {
            for outcome in [ScheduledReviews.Outcome.failed, .busy, .submitted] {
                let center = ReviewCenter()
                let clock = ReviewClock(center: center)
                let first = center.attempts.begin(place, due: due, now: due)
                let version = try #require(first)
                if beforeStop { _ = clock.stop() }
                _ = center.attempts.finish(place, due: due, version: version, outcome: outcome, now: due)
                if !beforeStop { _ = clock.stop() }
                let next = center.attempts.begin(place, due: due, now: due)
                #expect((next != nil) == (outcome != .submitted))
            }
        }
    }

    @Test func changingTheClientWhileBusyReleasesOnlyTheUnsubmittedAttempt() throws {
        var attempts = ScheduledReviews()
        let first = attempts.begin(place, due: due, now: due)
        let old = try #require(first)
        attempts.changed(place)
        let current = attempts.finish(place, due: due, version: old, outcome: .busy, now: due)
        #expect(!current && attempts.retry.isEmpty)
        let next = attempts.begin(place, due: due, now: due)
        let version = try #require(next)
        #expect(version != old)
        attempts.changed(place)
        _ = attempts.finish(place, due: due, version: version, outcome: .submitted, now: due)
        let repeatAttempt = attempts.begin(place, due: due, now: due)
        #expect(repeatAttempt == nil)
    }
}

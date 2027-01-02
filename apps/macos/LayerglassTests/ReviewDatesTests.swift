import Foundation
import Testing

@testable import Layerglass

struct ReviewDatesTests {
    private func dates(_ now: String, last: String, hour: UInt32 = 22, weekday: UInt32? = nil, zone: String = "UTC") throws -> ReviewDates {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: zone))
        return try ReviewDates(
            schedule: Schedule(hour: hour, weekday: weekday), last: Date(last, strategy: .iso8601),
            now: Date(now, strategy: .iso8601), calendar: calendar)
    }

    @Test func dailyAtTheScheduledInstantRunsExactlyOnce() throws {
        let now = "2026-12-28T22:00:00Z"
        let first = try dates(now, last: "2026-12-27T22:00:00Z")
        #expect(try first.due == Date(now, strategy: .iso8601))
        #expect(try first.next == Date("2026-12-29T22:00:00Z", strategy: .iso8601))
        #expect(try dates(now, last: now).due == nil)
    }

    @Test func aNewScheduleWaitsForItsFirstOccurrence() throws {
        let result = try dates("2026-12-28T20:00:00Z", last: "2026-12-28T19:00:00Z")
        #expect(result.due == nil)
        #expect(try result.next == Date("2026-12-28T22:00:00Z", strategy: .iso8601))
    }

    @Test func missingSeveralWeeksOnlyRunsTheLastMonday() throws {
        let result = try dates("2026-12-28T20:00:00Z", last: "2026-10-01T20:00:00Z", weekday: 1)
        #expect(try result.due == Date("2026-12-21T22:00:00Z", strategy: .iso8601))
        #expect(try result.next == Date("2026-12-28T22:00:00Z", strategy: .iso8601))
        let sunday = try dates("2026-12-28T20:00:00Z", last: "2026-10-01T20:00:00Z", weekday: 7)
        #expect(try sunday.due == Date("2026-12-27T22:00:00Z", strategy: .iso8601))
        #expect(try sunday.next == Date("2027-01-03T22:00:00Z", strategy: .iso8601))
    }

    @Test func changingTimeZoneRecomputesLocalHoursWithoutReplayingOlderInstants() throws {
        let now = "2026-12-28T14:00:00Z"
        let last = "2026-12-27T22:00:00Z"
        let tokyo = try dates(now, last: last, zone: "Asia/Tokyo")
        #expect(try tokyo.due == Date("2026-12-28T13:00:00Z", strategy: .iso8601))
        let london = try dates(now, last: "2026-12-28T13:00:00Z", zone: "Europe/London")
        #expect(london.due == nil)
        #expect(try london.next == Date("2026-12-28T22:00:00Z", strategy: .iso8601))
    }

    @Test func missingSpringHourRunsAtTheFirstValidInstant() throws {
        let result = try dates("2026-03-08T07:15:00Z", last: "2026-03-07T07:00:00Z", hour: 2, zone: "America/New_York")
        #expect(try result.due == Date("2026-03-08T07:00:00Z", strategy: .iso8601))
        #expect(try result.next == Date("2026-03-09T06:00:00Z", strategy: .iso8601))
    }

    @Test func aHalfHourSpringGapStaysOnTheScheduledSunday() throws {
        let before = "2026-10-03T15:10:00Z"
        let after = "2026-10-03T15:31:00Z"
        let first = try Date("2026-10-03T15:30:00Z", strategy: .iso8601)
        let zone = "Australia/Lord_Howe"
        for day in [UInt32(7), nil] {
            let pending = try dates(before, last: before, hour: 2, weekday: day, zone: zone)
            #expect(pending.due == nil && pending.next == first)
            let due = try dates(after, last: before, hour: 2, weekday: day, zone: zone)
            #expect(due.due == first)
            let next = day == nil ? "2026-10-04T15:00:00Z" : "2026-10-10T15:00:00Z"
            #expect(try due.next == Date(next, strategy: .iso8601))
        }
    }

    @Test func aClockCorrectionKeepsTheNextLocalOccurrence() throws {
        let corrected = "2026-12-28T20:00:00Z"
        let result = try dates(corrected, last: "2026-12-31T22:01:00Z")
        let next = "2026-12-28T22:00:00Z"
        #expect(result.due == nil)
        #expect(try result.next == Date(next, strategy: .iso8601))
        #expect(try dates(next, last: corrected).due == result.next)
    }

    @Test func repeatedAutumnHourUsesOnlyTheFirstOccurrence() throws {
        let now = "2026-11-01T06:30:00Z"
        let first = "2026-11-01T05:00:00Z"
        let missed = try dates(now, last: "2026-10-31T05:00:00Z", hour: 1, zone: "America/New_York")
        #expect(try missed.due == Date(first, strategy: .iso8601))
        let ran = try dates(now, last: first, hour: 1, zone: "America/New_York")
        #expect(ran.due == nil)
        #expect(try ran.next == Date("2026-11-02T06:00:00Z", strategy: .iso8601))
    }
}

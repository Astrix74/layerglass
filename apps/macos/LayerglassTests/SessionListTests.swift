import Foundation
import Testing

@testable import Layerglass

struct SessionListTests {
    private let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return calendar
    }()
    private let now = Date(timeIntervalSince1970: 1_798_372_800) // 2026-12-27 12:00 UTC

    private func session(_ id: String, daysAgo: Double?) -> SessionSummary {
        let time = daysAgo.map { Int64((now.timeIntervalSince1970 - $0 * 86_400) * 1000) }
        return SessionSummary(
            id: id, title: id, folder: "", started: time, lastActive: time, size: 0, version: nil, model: nil, branch: nil,
            subagents: 0, counts: nil)
    }

    @Test func sessionsAreGroupedByCalendarDay() {
        let rows = [
            session("this morning", daysAgo: 0.4), session("last night", daysAgo: 0.6), session("last week", daysAgo: 6),
            session("three weeks ago", daysAgo: 21), session("november", daysAgo: 40), session("also november", daysAgo: 45),
            session("october", daysAgo: 70), session("undated", daysAgo: nil),
        ]
        let days = SessionDay.group(rows, now: now, calendar: calendar)
        #expect(
            days.map { $0.rows.map(\.id) } == [
                ["this morning"], ["last night"], ["last week"], ["three weeks ago"], ["november", "also november"], ["october"],
                ["undated"],
            ])
        #expect(Set(days.map(\.title)).count == days.count)
    }

    @Test func anOutOfOrderRowDoesNotSplitADay() {
        let rows = [session("a", daysAgo: 0), session("b", daysAgo: 1), session("c", daysAgo: 0)]
        let days = SessionDay.group(rows, now: now, calendar: calendar)
        #expect(days.map { $0.rows.map(\.id) } == [["a", "c"], ["b"]])
    }

    @Test func aRowKeepsItsIdentityWhenItsDayChanges() {
        let ids = { (daysAgo: Double) in SessionDay.lines([self.session("a", daysAgo: daysAgo)]).map(\.id) }
        #expect(ids(0).last == "a" && ids(40).last == "a")
        #expect(ids(0).first != ids(40).first)
    }

    @Test func futureSessionsKeepTheirOwnCalendarDatesAfterAClockChange() {
        let rows = [
            session("later", daysAgo: -3), session("next", daysAgo: -1), session("same day", daysAgo: -1.2), session("now", daysAgo: 0),
        ]
        let days = SessionDay.group(rows, now: now, calendar: calendar)
        #expect(days.map { $0.rows.map(\.id) } == [["later"], ["next", "same day"], ["now"]])
        let style = Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone).year().month().day()
        #expect(days.first?.title == now.addingTimeInterval(3 * 86_400).formatted(style))
        #expect(days.last?.title == String(localized: "Today"))
    }

    @Test func sessionTimestampsMatchTheHeaderAndUseLocalDateNames() {
        let summary = session("same time", daysAgo: 0)
        #expect(summary.timeRange == now.formatted(.sessionTime))
        #expect(now.formatted(.sessionTime) == now.formatted(date: .abbreviated, time: .shortened))
        var chinese = Date.FormatStyle.sessionTime.locale(Locale(identifier: "zh-Hans-CN"))
        chinese.calendar = calendar
        chinese.timeZone = calendar.timeZone
        #expect(now.formatted(chinese).contains("2026年12月27日"))
        #expect(now.formatted(chinese.locale(Locale(identifier: "en-US"))).contains("Dec 27, 2026"))
    }

    @Test func rowsShowTheHourOnlyWhileTheDayIsObvious() {
        let time = { (days: Double) in now.addingTimeInterval(-days * 86_400) }
        let show = { (date: Date) in SessionDay.time(date, now: now, calendar: calendar) }
        let style = Date.FormatStyle(calendar: calendar, timeZone: calendar.timeZone)
        #expect(show(time(1)) == time(1).formatted(style.hour().minute()))
        #expect(show(time(2)) == time(2).formatted(style.month().day()))
        #expect(show(time(-1)) == time(-1).formatted(style.month().day()))
    }

    @MainActor @Test func visibleRowsAloneDoNotAuthorizeAReview() {
        let listing = SessionListing()
        listing.close()
        listing.replaceRows([session("a", daysAgo: 0)])
        listing.selectVisible()
        #expect(listing.state == .ready && listing.selected == ["a"])
        #expect(listing.authorized == nil)
    }

    @MainActor @Test func aSelectionRestoredBeforeTheListIsReadKeepsTheSessionsThatStillExist() {
        let listing = SessionListing()
        listing.restore(["a", "gone"])
        listing.replaceRows([session("a", daysAgo: 0), session("b", daysAgo: 0)])
        #expect(listing.selected == ["a"])
        listing.close()
        listing.replaceRows([session("b", daysAgo: 0)])
        listing.restore(["b", "gone"])
        #expect(listing.selected == ["b"])
    }

    @MainActor @Test func distinguishSameTitleByProjectAndBranch() {
        let listing = SessionListing()
        var first = session("one", daysAgo: 0)
        first.title = "Review notes"
        first.folder = "~/work/atlas"
        first.branch = "feature/search"
        var second = first
        second.id = "two"
        second.folder = "~/work/other"
        listing.replaceRows([first, second])
        listing.filter = "review ATLAS search"
        #expect(listing.visible.map(\.id) == ["one"])
        listing.selectVisible()
        #expect(listing.selected == ["one"])
        listing.filter = "atlas other"
        #expect(listing.visible.isEmpty)
    }

    @MainActor @Test func filteringAndSelectingAllOnlySelectTheVisibleRows() {
        let listing = SessionListing()
        let rows = ["coupon code", "coupon store", "notes"].map { session($0, daysAgo: 0) }
        listing.replaceRows(rows)
        listing.selected = ["notes"]
        listing.filter = "CODE coupon"
        #expect(listing.visible.map(\.id) == ["coupon code"] && listing.selected == ["notes"])
        listing.selectVisible()
        #expect(listing.selected == ["coupon code"])
        listing.filter = ""
        listing.selectVisible()
        #expect(listing.selected.count == 3)
        listing.replaceRows([session("fix `foo`.swift", daysAgo: 0), session("", daysAgo: 0)])
        listing.filter = "foo.swift"
        #expect(listing.visible.count == 1)
        listing.filter = "`foo`"
        #expect(listing.visible.count == 1)
        listing.filter = sessionName("")
        #expect(listing.visible.map(\.id) == [""])
        listing.filter = ""
        listing.selected = [rows[1].id]
        listing.replaceRows([rows[1]])
        #expect(listing.selected == ["coupon store"])
        listing.close()
        #expect(listing.selected.isEmpty && listing.rows.isEmpty)
    }

    @MainActor @Test func unavailableSessionsKeepTheirSelectionUntilTheNextSuccessfulList() async throws {
        let fixture = SessionFixture(noHandle: .init())
        let listing = SessionListing()
        let rows = ["a", "b", "gone"].map { session($0, daysAgo: 0) }
        fixture.list.summaries.withLock { $0 = rows }
        listing.show(ReviewPlace(tool: .codex, setup: "one", project: nil), from: fixture)
        defer { listing.close() }
        await listing.loading?.value
        listing.selection("a").wrappedValue = true
        listing.selection("gone").wrappedValue = true
        try #require(listing.selected == ["a", "gone"])
        fixture.fails.withLock { $0 = true }
        for _ in 0..<2 {
            listing.reload()
            await listing.loading?.value
            try #require(listing.state == .failed(LayerglassError.SessionDatabaseBusy.sentence))
            #expect(!listing.canSelect)
            #expect(!listing.selectVisible())
            #expect(!listing.clearSelection())
            listing.selection("a").wrappedValue = false
            #expect(listing.selected == ["a", "gone"])
        }
        fixture.list.summaries.withLock { $0 = Array(rows.prefix(2)) }
        fixture.fails.withLock { $0 = false }
        listing.reload()
        await listing.loading?.value
        #expect(listing.selected == ["a"])
        #expect(listing.canSelect && listing.selectVisible())
        #expect(listing.selected == ["a", "b"])
        #expect(listing.clearSelection() && listing.selected.isEmpty)
    }
}

// If repeated reads of the same session fail, the old body and actions must disappear. The user's selection must remain
// valid after recovery.
import Foundation
import Testing

@testable import Layerglass

@MainActor
struct SessionRecoveryTests {
    private let fixture = SessionFixture(noHandle: .init())
    private let listing = SessionListing()

    private func open() async -> OpenedSession {
        listing.show(ReviewPlace(tool: .codex, setup: "one", project: nil), from: fixture)
        let session = OpenedSession(id: "a", in: listing)
        await session.reading?.value
        return session
    }

    private func refresh(_ session: OpenedSession, busy: Bool) async {
        fixture.fails.withLock { $0 = busy }
        fixture.list.session.busy.withLock { $0 = busy }
        listing.reload()
        session.reload()
        await session.reading?.value
        await listing.loading?.value
    }

    @Test func aBusyListDoesNotReportAMissingSessionOnRepeatedRefreshes() async throws {
        let session = await open()
        defer { session.close() }
        let full = try #require(session.detail)
        session.panel = .file(0)
        session.filled = true
        let busy = LayerglassError.SessionDatabaseBusy.sentence
        for _ in 0..<2 {
            await refresh(session, busy: true)
            #expect(listing.state == .failed(busy))
            #expect(session.state == .failed(busy))
            #expect(session.detail == nil && session.rows.isEmpty)
            #expect(session.panel == nil && !session.filled)
        }
        await refresh(session, busy: false)
        #expect(session.state == .ready(full))
        #expect(session.panel == nil && !session.filled)
    }

    @Test func recoveryWaitsForNewMatchesBeforePublishingAnyRows() async throws {
        let source = fixture.list.session
        let turns = [SessionFixture.turn(0), SessionFixture.turn(1)]
        let hit = SessionStep(
            number: 0, turn: 0, kind: .edit, tool: "Edit", title: "needle", time: nil, duration: nil, status: .done,
            exitCode: nil, added: 1, removed: 0, files: 1, hasContent: true, subagent: nil, revision: 0)
        source.turns.withLock { $0 = turns }
        source.matches.withLock { $0 = [SessionMatch(turn: 0, words: false, steps: [hit])] }
        let session = await open()
        defer {
            source.finishSearch.signal()
            session.close()
        }
        session.filter = .edits
        session.query = " needle "
        source.finishSearch.signal()
        for _ in 0..<200 where session.rows.last != .step(hit) { try await Task.sleep(for: .milliseconds(10)) }
        try #require(session.rows == [.turn(turns[0], open: true), .step(hit)])
        try #require(source.searches.withLock { $0 } == 1)
        session.reached(.step(0))
        session.panel = .step(0)
        session.filled = true
        await refresh(session, busy: true)
        await refresh(session, busy: true)
        #expect(session.panel == nil && !session.filled && session.flashed == nil)
        #expect(session.query == " needle " && session.filter == .edits)
        source.matches.withLock { $0 = [SessionMatch(turn: 1, words: true, steps: [])] }
        let recovery = Task { await refresh(session, busy: false) }
        for _ in 0..<200 where source.searches.withLock({ $0 }) < 2 { try await Task.sleep(for: .milliseconds(10)) }
        try #require(source.searches.withLock { $0 } == 2)
        #expect(session.state == .reading)
        #expect(session.rows.isEmpty)
        source.finishSearch.signal()
        await recovery.value
        #expect(session.detail?.turns == turns)
        #expect(session.rows.map(\.id) == [.turn(1), .rest(1)])
        #expect(session.panel == nil && session.target == nil && session.flashed == nil)
    }

    @Test func aCollapsedOnlyTurnStaysCollapsedAfterRepeatedFailures() async throws {
        let only = SessionFixture.turn(0)
        fixture.list.session.turns.withLock { $0 = [only] }
        let session = await open()
        defer { session.close() }
        try #require(session.rows.first == .turn(only, open: true))
        session.toggle(0)
        try #require(session.rows == [.turn(only, open: false)])
        await refresh(session, busy: true)
        await refresh(session, busy: true)
        await refresh(session, busy: false)
        #expect(session.rows == [.turn(only, open: false)])
    }

    @Test func aCollapsedMatchStaysClosedWhileNewHitsOpen() async throws {
        let source = fixture.list.session
        let turns = [SessionFixture.turn(0), SessionFixture.turn(1)]
        source.turns.withLock { $0 = turns }
        let first = SessionMatch(turn: 0, words: true, steps: [])
        source.matches.withLock { $0 = [first] }
        let session = await open()
        defer {
            source.finishSearch.signal()
            session.close()
        }
        session.filter = .edits
        session.query = "needle"
        source.finishSearch.signal()
        for _ in 0..<200 where session.rows.last?.id != .rest(0) { try await Task.sleep(for: .milliseconds(10)) }
        try #require(session.rows.last?.id == .rest(0))
        session.toggle(0)
        try #require(session.rows == [.turn(turns[0], open: false)])
        await refresh(session, busy: true)
        source.matches.withLock { $0.append(SessionMatch(turn: 1, words: true, steps: [])) }
        source.finishSearch.signal()
        await refresh(session, busy: false)
        #expect(session.rows == [.turn(turns[0], open: false), .turn(turns[1], open: true), .rest(turn: 1, count: 1)])
    }

    @Test func recoveryReloadsThePagesThatWereVisibleWithoutReopeningTheStep() async throws {
        let source = fixture.list.session
        let only = SessionFixture.turn(0)
        source.turns.withLock { $0 = [only] }
        let session = await open()
        defer { session.close() }
        let old = SessionStep(
            number: 0, turn: 0, kind: .edit, tool: "Edit", title: "old", time: nil, duration: nil, status: .done,
            exitCode: nil, added: 1, removed: 0, files: 1, hasContent: true, subagent: nil, revision: 0)
        session.install(try #require(session.detail), steps: [0: [old]])
        session.panel = .step(0)
        session.filled = true
        await refresh(session, busy: true)
        await refresh(session, busy: true)
        #expect(session.step(0) == nil && session.panel == nil)
        var new = old
        new.title = "new"
        source.page.withLock { $0 = [new] }
        source.release.signal()
        await refresh(session, busy: false)
        #expect(session.rows == [.turn(only, open: true), .step(new)])
        #expect(session.panel == nil && !session.filled && session.target == nil)
    }
}

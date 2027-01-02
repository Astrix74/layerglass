// Checks how expanded groups, partially loaded steps, and filters affect the single column of timeline rows.
import Foundation
import Testing

@testable import Layerglass

struct TimelineTests {
    private func turn(_ number: UInt32, _ speaker: Speaker = .user, steps: UInt32 = 0, edits: UInt32 = 0) -> SessionTurn {
        SessionTurn(
            number: number, speaker: speaker, time: nil, duration: nil, text: "", fragments: [], shortened: false, reply: "", steps: steps,
            tally: StepTally(
                thinking: 0, replies: steps - edits, reads: 0, searches: 0, edits: edits, commands: 0, web: 0, mcp: 0, subagents: 0,
                other: 0, failures: 0), tokens: nil)
    }

    private func step(_ number: UInt32, turn: UInt32) -> SessionStep {
        SessionStep(
            number: number, turn: turn, kind: .edit, tool: "Edit", title: "a.txt", time: nil, duration: nil, status: .done,
            exitCode: nil, added: 1, removed: 0, files: 1, hasContent: true, subagent: nil, revision: 0)
    }

    @Test func englishExpansionLabelsDistinguishOneStepFromSeveral() throws {
        let english = try #require(Bundle.main.url(forResource: "en", withExtension: "lproj").flatMap(Bundle.init(url:)))
        let locale = Locale(identifier: "en")
        for count in [1, 2] {
            let all = String(localized: "Show all \(count) steps", bundle: english, locale: locale)
            let filtered = String(localized: "Show all \(count) steps of this type", bundle: english, locale: locale)
            #expect(all == (count == 1 ? "Show 1 step" : "Show all 2 steps"))
            #expect(filtered == (count == 1 ? "Show 1 step of this type" : "Show all 2 steps of this type"))
        }
    }

    @Test func summariesCountOperationsWithoutRepeatingTheReply() {
        var words = turn(0, steps: 1)
        words.tally.thinking = 2
        #expect(words.summary == "2 thoughts" || words.summary == "思考 2")
        words.reply = "Done"
        #expect(words.summary.isEmpty)
        words.tally.edits = 1
        words.tally.thinking = 0
        #expect(words.summary == "1 edit" || words.summary == "编辑 1")
    }

    @MainActor @Test func aShorterRefreshReplacesAllStepsAndClosesTheMissingStep() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        session.install(SessionFixture.detail([turn(0, steps: 2)]), steps: [0: [step(0, turn: 0), step(1, turn: 0)]])
        session.panel = .step(1)
        session.filled = true
        var fresh = step(0, turn: 0)
        fresh.title = "fresh"
        let shorter = turn(0, steps: 1)
        session.install(SessionFixture.detail([shorter]), steps: [0: [fresh]])
        #expect(session.rows == [.turn(shorter, open: true), .step(fresh)])
        #expect(session.step(1) == nil)
        #expect(session.panel == nil && !session.filled)
        session.panel = .step(0)
        fresh.title = "replaced again"
        session.install(SessionFixture.detail([shorter]), steps: [0: [fresh]])
        #expect(session.panel == .step(0) && session.step(0) == fresh)
    }

    @MainActor @Test func unrelatedUpdatesPreserveTheReadingPositionInThePanel() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        let first = step(0, turn: 0)
        var second = step(1, turn: 0)
        var full = SessionFixture.detail([turn(0, steps: 2)], withFile: true)
        session.install(full, steps: [0: [first, second]])
        session.panel = .step(0)
        let initial = session.panelRevision
        second.title = "elsewhere"
        full.turns.append(turn(1))
        session.install(full, steps: [0: [first, second]])
        #expect(session.panelRevision == initial)
        var changed = first
        changed.added = 4
        session.install(full, steps: [0: [changed, second]])
        #expect(session.panelRevision == initial + 1)
        for item in [SessionPanelItem.words(0), .file(0), .rule(0)] {
            session.panel = item
            let revision = session.panelRevision
            full.turns[1].text += "more"
            session.install(full, steps: [0: [changed, second]])
            #expect(session.panelRevision == revision)
            full.turns[0].text += "changed"
            full.files[0].added += 1
            full.rules[0].time = Int64(revision + 1)
            session.install(full, steps: [0: [changed, second]])
            #expect(session.panel == item && session.panelRevision == revision + 1)
        }
    }

    @MainActor @Test func aMissingSessionClosesTheFilledPanelAndCancelsNavigationUntilRecovery() async throws {
        let fixture = SessionFixture(noHandle: .init())
        let listing = SessionListing()
        listing.show(ReviewPlace(tool: .codex, setup: "one", project: nil), from: fixture)
        let session = OpenedSession(id: "a", in: listing)
        defer { session.close() }
        await session.reading?.value
        let full = try #require(session.detail)
        session.jump(to: 0)
        session.panel = .file(0)
        session.filled = true
        fixture.list.summaries.withLock { $0 = [] }
        listing.reload()
        session.reload(reopen: true)
        await session.reading?.value
        #expect(listing.state == .ready && listing.rows.isEmpty)
        #expect(session.state == .failed(LayerglassError.SessionGone.sentence))
        #expect(session.panel == nil && !session.filled)
        #expect(session.target == nil && session.detail == nil)
        fixture.list.summaries.withLock { $0 = [full.summary] }
        listing.reload()
        session.reload(reopen: true)
        await session.reading?.value
        #expect(session.state == .ready(full))
        #expect(session.panel == nil && session.target == nil)
    }

    @MainActor @Test func aPendingExpansionCannotSurviveRemovalOrClose() async throws {
        for closing in [false, true] {
            let fixture = SessionFixture(noHandle: .init())
            let listing = SessionListing()
            listing.show(ReviewPlace(tool: .codex, setup: "one", project: nil), from: fixture)
            let session = OpenedSession(id: "a", in: listing)
            defer {
                fixture.list.session.release.signal()
                session.close()
            }
            await session.reading?.value
            try #require(session.source != nil)
            let first = turn(0)
            let second = turn(1, steps: 1)
            let full = SessionFixture.detail([first, second])
            session.install(full, steps: [:])
            session.toggle(1)
            #expect(session.rows.last == .turn(second, open: false))
            if closing {
                session.close()
            } else {
                session.install(SessionFixture.detail([first]), steps: [:])
            }
            try await Task.sleep(for: Motion.patience * 2)
            if !closing { session.install(full, steps: [:]) }
            #expect(session.rows == [.turn(first, open: false), .turn(second, open: false)])
        }
    }

    @MainActor @Test func aRemovedGroupIsForgottenEvenIfItsNumberComesBack() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        let first = turn(0)
        let second = turn(1, steps: 1)
        session.install(SessionFixture.detail([first, second]), steps: [1: [step(0, turn: 1)]])
        session.toggle(1)
        session.panel = .words(1)
        session.install(SessionFixture.detail([first]), steps: [1: []])
        #expect(session.panel == nil && session.step(0) == nil)
        session.install(SessionFixture.detail([first, second]), steps: [:])
        #expect(session.rows == [.turn(first, open: false), .turn(second, open: false)])
    }

    @MainActor @Test func disappearingFilesAndRulesCloseTheirDetails() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        for item in [SessionPanelItem.file(0), .rule(0)] {
            let full = SessionFixture.detail([turn(0)], withFile: true)
            session.install(full, steps: [:])
            session.panel = item
            session.install(full, steps: [:])
            #expect(session.panel == item)
            session.install(SessionFixture.detail([turn(0)]), steps: [:])
            #expect(session.panel == nil)
        }
    }

    @Test func anOldPageCannotReplaceTheNewPageOrCancelItsRequest() throws {
        var pages = TimelinePaging()
        let old = pages.request(0)
        let before = try #require(old)
        pages.pause()
        let during = pages.request(1)
        #expect(during == nil)
        let waiting = pages.resume()
        #expect(waiting == [0, 1])
        let next = pages.request(0)
        let after = try #require(next)
        let obsolete = pages.finish(0, version: before)
        let current = pages.finish(0, version: after)
        #expect(!obsolete && current)
        _ = pages.request(0)
        pages.pause()
        pages.reset()
        let discarded = pages.resume()
        #expect(discarded.isEmpty)
    }

    @Test func onlyOpenTurnsShowTheirSteps() {
        let turns = [turn(0, steps: 1), turn(1, steps: 1)]
        let rows = TimelineFilter.all.rows(turns: turns, open: [1], steps: [0: [step(0, turn: 0)], 1: [step(1, turn: 1)]])
        #expect(rows.map(\.id) == [.turn(0), .turn(1), .step(1)])
    }

    @Test func aTurnThatIsNotFullyReadEndsWithARowThatFetchesMore() {
        let turns = [turn(0, steps: 3)]
        let empty = TimelineFilter.all.rows(turns: turns, open: [0], steps: [:])
        #expect(empty.last == .more(turn: 0, loaded: 0, left: 3))
        let some = TimelineFilter.all.rows(turns: turns, open: [0], steps: [0: [step(0, turn: 0)]])
        #expect(some.last == .more(turn: 0, loaded: 1, left: 2) && some.last?.id != empty.last?.id)
        let all = TimelineFilter.all.rows(turns: turns, open: [0], steps: [0: (0..<3).map { step($0, turn: 0) }])
        #expect(all.count == 4)
    }

    @Test func aFilterHidesTurnsWithoutAMatch() {
        let turns = [turn(0, steps: 4), turn(1, .automatic, steps: 5, edits: 2)]
        let rows = TimelineFilter.edits.rows(turns: turns, open: [0, 1], steps: [:])
        #expect(rows == [.turn(turns[1], open: true), .more(turn: 1, loaded: 0, left: 2)])
    }

    @Test func searchKeepsTheMatchingGroupsAndCombinesWithStepFilters() {
        let turns = [turn(0, steps: 1), turn(1, steps: 1, edits: 1), turn(2, steps: 1)]
        let matches: [UInt32: SessionMatch] = [
            0: .init(turn: 0, words: true, steps: []), 1: .init(turn: 1, words: false, steps: [step(1, turn: 1)]),
        ]
        let shown = TimelineFilter.all.rows(turns: turns, open: [1], steps: [1: [step(1, turn: 1)]], matches: matches)
        #expect(shown.map(\.id) == [.turn(0), .turn(1), .step(1)])
        let opened = TimelineFilter.all.rows(turns: turns, open: [0, 1], steps: [0: [step(0, turn: 0)]], matches: matches)
        #expect(opened.map(\.id) == [.turn(0), .rest(0), .turn(1), .step(1)])
        let edits = TimelineFilter.edits.rows(turns: turns, open: [], steps: [:], matches: matches)
        #expect(edits.map(\.id) == [.turn(1)])
    }

    @Test func aGroupFoundBySearchListsOnlyItsMatchesUntilAskedForAll() {
        let turns = [turn(0, steps: 500)]
        let matches: [UInt32: SessionMatch] = [0: .init(turn: 0, words: false, steps: [step(450, turn: 0)])]
        let found = TimelineFilter.all.rows(turns: turns, open: [0], steps: [:], matches: matches)
        #expect(found.map(\.id) == [.turn(0), .step(450), .rest(0)])
        #expect(TimelineRow.ends(of: found) == [.rest(0)])
        let whole = TimelineFilter.all.rows(turns: turns, open: [0], steps: [:], matches: matches, whole: [0])
        #expect(whole.map(\.id) == [.turn(0), .more(0, 0)])
    }

    @MainActor @Test func everyGroupFoundBySearchOpensEvenWhenOnlyTheMessageMatches() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        session.install(SessionFixture.detail([turn(0, steps: 3), turn(1, steps: 1)]), steps: [:])
        session.adopt([SessionMatch(turn: 0, words: true, steps: [])])
        #expect(session.rows.map(\.id) == [.turn(0), .rest(0)])
    }

    @MainActor @Test func aStepFoundOnlyBySearchStaysOpenWhileTheSessionIsReadAgain() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        let full = SessionFixture.detail([turn(0, steps: 500)])
        session.install(full, steps: [0: [step(0, turn: 0)]])
        var match = SessionMatch(turn: 0, words: false, steps: [step(450, turn: 0)])
        session.adopt([match])
        session.panel = .step(450)
        session.install(full, steps: [0: [step(0, turn: 0)]])
        #expect(session.panel == .step(450))
        let revision = session.panelRevision
        session.adopt([match])
        #expect(session.panelRevision == revision)
        match.steps[0].title = "changed"
        session.adopt([match])
        #expect(session.panel == .step(450) && session.panelRevision == revision + 1)
        session.adopt([])
        #expect(session.panel == nil)
    }

    @MainActor @Test func anOpenStepClosesWhenANewSearchNoLongerListsIt() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        session.install(SessionFixture.detail([turn(0, steps: 2), turn(1, steps: 1)]), steps: [0: [step(0, turn: 0), step(1, turn: 0)]])
        session.adopt([SessionMatch(turn: 0, words: false, steps: [step(1, turn: 0)])])
        session.panel = .step(1)
        session.adopt([SessionMatch(turn: 1, words: true, steps: [])])
        #expect(session.step(1) != nil && session.panel == nil)
    }

    @MainActor @Test func aStepOpenedFromTheOldRowsClosesWhenTheNewSearchArrives() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        session.install(SessionFixture.detail([turn(0, steps: 2)]), steps: [:])
        session.adopt([SessionMatch(turn: 0, words: false, steps: [step(0, turn: 0)])])
        session.panel = .step(1)
        session.adopt([])
        #expect(session.rows.isEmpty && session.panel == nil)
    }

    @MainActor @Test func closingAGroupAlsoClosesItsOpenStep() {
        let session = OpenedSession(id: "a", in: SessionListing())
        defer { session.close() }
        session.install(
            SessionFixture.detail([turn(0, steps: 1), turn(1, steps: 1)]), steps: [0: [step(0, turn: 0)], 1: [step(1, turn: 1)]])
        session.toggle(0)
        session.toggle(1)
        session.panel = .step(1)
        session.toggle(0)
        #expect(session.panel == .step(1))
        session.toggle(1)
        #expect(session.panel == nil)
    }

    @MainActor @Test func aJumpClearsFiltersAndSelectsTheTargetTurn() {
        let session = OpenedSession(id: "a", in: SessionListing())
        session.section = .files
        session.panel = .file(1)
        session.filter = .failures
        session.query = "other"
        session.jump(to: 7)
        #expect(session.section == .timeline && session.panel == nil)
        #expect(session.filter == .all && session.query.isEmpty && session.target == .turn(7))
        session.close()
    }
}

struct TimelineDayTests {
    private func turn(_ number: UInt32, _ hours: Int64?) -> SessionTurn {
        SessionTurn(
            number: number, speaker: .user, time: hours.map { $0 * 3_600_000 }, duration: nil, text: "", fragments: [], shortened: false,
            reply: "",
            steps: 0,
            tally: StepTally(
                thinking: 0, replies: 0, reads: 0, searches: 0, edits: 0, commands: 0, web: 0, mcp: 0, subagents: 0, other: 0,
                failures: 0), tokens: nil)
    }

    @Test func aDateAppearsOnlyWhenTheDayChangesInASessionThatSpansSeveralDays() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let rows = { (turns: [SessionTurn]) in
            TimelineFilter.all.rows(turns: turns, open: [], steps: [:], calendar: calendar).map(\.id)
        }
        let start = Date(timeIntervalSince1970: 0)
        #expect(rows([turn(0, 1), turn(1, 23)]) == [.turn(0), .turn(1)])
        #expect(
            rows([turn(0, 1), turn(1, nil), turn(2, 23), turn(3, 25)])
                == [.day(start, turn: 0), .turn(0), .turn(1), .turn(2), .day(start.addingTimeInterval(86_400), turn: 3), .turn(3)])
    }

    @Test func aReturningDateGetsItsOwnHeadingInRecordOrder() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        for hours in [[1, 25, 2], [1, 25, 2, 49]] {
            let turns = hours.enumerated().map { turn(UInt32($0.offset), Int64($0.element)) }
            let rows = TimelineFilter.all.rows(turns: turns, open: [], steps: [:], calendar: calendar)
            let dates = rows.compactMap { row -> Date? in
                if case .day(let day, _) = row { return day }
                return nil
            }
            #expect(dates == hours.map { Date(timeIntervalSince1970: Double($0 / 24 * 86_400)) })
            #expect(Set(rows.map(\.id)).count == rows.count)
        }
    }

    @Test func eachCardEndsWithItsLastVisibleRow() {
        let rows: [TimelineRow] = [
            .turn(turn(0, 1), open: false), .turn(turn(1, 2), open: true), .more(turn: 1, loaded: 0, left: 2), .day(.now, turn: 2),
            .turn(turn(2, 30), open: false),
        ]
        #expect(TimelineRow.ends(of: rows) == [.turn(0), .more(1, 0), .turn(2)])
    }
}

struct TextPiecesTests {
    @Test func piecesJoinBackIntoTheWholeText() {
        let text = (0..<500).map { "line \($0)" }.joined(separator: "\n")
        let pieces = TextPieces.split(text)
        #expect(pieces.count == 7 && pieces.joined(separator: "\n") == text)
        #expect(TextPieces.split(text + "\n") == pieces)
    }

    @Test func aLongLineIsCutWithoutLosingAnything() {
        let text = String(repeating: "x", count: 40_000)
        let pieces = TextPieces.split(text)
        #expect(pieces.count == 3 && pieces.joined() == text)
        let words = String(repeating: "字👩‍👩‍👧", count: 4_000)
        #expect(TextPieces.split(words).joined() == words)
        #expect(
            TextPieces.split(String(repeating: "a\r\n", count: 81)) == [
                Array(repeating: "a", count: 80).joined(separator: "\r\n"), "a",
            ])
    }

    @Test func shortAndEmptyTextStaysInOnePiece() {
        #expect(TextPieces.split("one") == ["one"])
        #expect(TextPieces.split("") == [""])
        #expect(TextPieces.split("\n\n") == ["\n"])
    }

    @Test func linksInARecordedMessageCannotBeOpened() {
        let styled = TextPieces.prose("See [**the docs**](https://example.test) and `code`")
        #expect(String(styled.characters) == "See the docs and code")
        #expect(styled.runs.allSatisfy { $0.link == nil })
    }

    @Test func diffLinesOfTheSameKindShareOneBlockAndKeepTheirSigns() {
        let diff = "@@ -1,2 +1,3 @@\n same\n-old\n+new\n+more\n@@ -9 +10,2 @@ func\n \n+last\n\\ No newline at end of file\n"
        #expect(
            DiffBlock.split(diff) == [
                .unchanged("  same"), .removed("- old"), .added("+ new\n+ more"), .line(10), .unchanged("  "), .added("+ last"), .noNewline,
            ])
        #expect(DiffBlock.split("old mode 0644\nnew mode 0600\n") == [.mode(from: "0644", to: "0600")])
        #expect(
            DiffBlock.split("old mode /dev/null\nnew mode 0644\n@@ -0,0 +1 @@\n+one\n") == [.mode(from: nil, to: "0644"), .added("+ one")])
        #expect(DiffBlock.split("old mode 0644\nnew mode 0600\nBinary files differ\n") == [.mode(from: "0644", to: "0600"), .binary])
        #expect(DiffBlock.split("").isEmpty)
        #expect(
            DiffBlock.split("@@ -1,2 +1,2 @@\n one\r\n-two\r\n+three\r\n") == [
                .unchanged("  one"), .removed("- two"), .added("+ three"),
            ])
    }
}

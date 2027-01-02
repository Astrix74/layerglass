import Foundation
import Synchronization

@testable import Layerglass

final class SessionFixture: Snapshot, @unchecked Sendable {
    let list = List(noHandle: .init())
    let fails = Mutex(false)

    override func sessions(setup: String, project: String?, reading: SessionReading) throws -> FoundSessions {
        if fails.withLock({ $0 }) { throw LayerglassError.SessionDatabaseBusy }
        return list
    }

    static func turn(_ number: UInt32) -> SessionTurn {
        SessionTurn(
            number: number, speaker: .user, time: nil, duration: nil, text: "Example \(number)", fragments: [], shortened: false, reply: "",
            steps: 1,
            tally: StepTally(
                thinking: 0, replies: 0, reads: 0, searches: 0, edits: 1, commands: 0, web: 0, mcp: 0, subagents: 0, other: 0, failures: 0),
            tokens: nil)
    }

    static func detail(_ turns: [SessionTurn], withFile: Bool = false) -> SessionDetail {
        let summary = SessionSummary(
            id: "a", title: "Example", folder: "", started: nil, lastActive: nil, size: 0, version: nil, model: nil, branch: nil,
            subagents: 0, counts: nil)
        let none = StepTally(
            thinking: 0, replies: 0, reads: 0, searches: 0, edits: 0, commands: 0, web: 0, mcp: 0, subagents: 0, other: 0, failures: 0)
        let info = SessionInfo(
            nativeId: "a", home: "", resume: nil, openedFrom: nil, models: [], provider: nil, efforts: [], permissions: [], commit: nil,
            repository: nil, links: [], tokens: nil, context: nil, cost: nil, working: nil, tally: none, interruptions: 0,
            compactions: 0, serviceErrors: 0, added: 0, removed: 0, used: [], servers: [])
        let file = SessionFile(path: "a.txt", added: 1, removed: 0, created: false, deleted: false, steps: [0])
        let rule = SessionRule(number: 0, path: "CLAUDE.md", time: nil, now: .same)
        return SessionDetail(
            summary: summary, turns: turns, files: withFile ? [file] : [], rules: withFile ? [rule] : [], subagents: [],
            info: info, unknownRecords: 0, damagedRecords: 0)
    }

    final class List: FoundSessions, @unchecked Sendable {
        let session = SlowSession(noHandle: .init())
        let summaries = Mutex([SessionFixture.detail([]).summary])

        override func usable() -> Bool { true }

        override func rows() -> [SessionSummary] {
            summaries.withLock { $0 }
        }

        override func open(id: String) -> OpenSession? { rows().contains { $0.id == id } ? session : nil }
    }

    final class SlowSession: OpenSession, @unchecked Sendable {
        let release = DispatchSemaphore(value: 0)
        let page = Mutex<[SessionStep]>([])
        let busy = Mutex(false)
        let turns = Mutex<[SessionTurn]>([])
        let matches = Mutex<[SessionMatch]>([])
        let searches = Mutex(0)
        let finishSearch = DispatchSemaphore(value: 0)

        override func search(query: String, filter: StepFilter, reading: SessionReading) -> [SessionMatch] {
            searches.withLock { $0 += 1 }
            guard finishSearch.wait(timeout: .now() + 5) == .success, query == "needle", filter == .edits else { return [] }
            return matches.withLock { $0 }
        }

        override func read(reading: SessionReading) throws -> SessionUpdate? {
            if busy.withLock({ $0 }) { throw LayerglassError.SessionDatabaseBusy }
            return SessionUpdate(detail: SessionFixture.detail(turns.withLock { $0 }, withFile: true), messageVersions: [:])
        }

        override func steps(turn: UInt32, filter: StepFilter, from: UInt32, limit: UInt32) -> [SessionStep] {
            release.wait()
            return page.withLock { $0 }
        }
    }
}

// Messages at the bottom explain changes and failures. The app stays silent when sharing another window's file watch
// and reports when the system prevents it from watching files.
import Foundation
import Synchronization
import Testing

@testable import Layerglass

@MainActor
struct ChangeNoticeTests {
    private final class WatchCore: Core, @unchecked Sendable {
        let start = Mutex(WatchStart.started)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let reads = Mutex<[String]>([])
        let registered = Mutex(false)
        let release = DispatchSemaphore(value: 0)

        override func watch(listener: ChangeListener) -> WatchStart {
            registered.withLock { $0 = true }
            release.wait()
            return start.withLock { $0 }
        }

        func waitForRegistration() async throws {
            for _ in 0..<200 where !registered.withLock({ $0 }) { try await Task.sleep(for: .milliseconds(10)) }
            try #require(registered.withLock { $0 })
        }

        override func lookAgain() {
            let value = try? String(contentsOf: file, encoding: .utf8)
            reads.withLock { $0.append(value ?? "") }
        }
        override func retire() {}
        override func finishWatching() {}
    }

    @Test func improveChecksForChangesBetweenTheFirstScanAndRegistration() async throws {
        for start in [WatchStart.started, .joined, .unavailable] {
            let model = ImproveModel(visits: ImproveVisits(tool: .codex), shown: [], clients: [:], reviews: ReviewCenter())
            let core = WatchCore(noHandle: .init())
            _ = try model.opened.open { core }
            core.start.withLock { $0 = start }
            defer { try? FileManager.default.removeItem(at: core.file) }
            try "before".write(to: core.file, atomically: true, encoding: .utf8)
            core.lookAgain()
            let watching = Task { await model.watch() }
            do {
                defer { core.release.signal() }
                try await core.waitForRegistration()
                try "after".write(to: core.file, atomically: true, encoding: .utf8)
            }
            await watching.value
            #expect(core.reads.withLock { $0 } == (start == .joined ? ["before"] : ["before", "after"]))
            #expect((model.changes.notice?.isProblem == true) == (start == .unavailable))
            await model.retire(after: nil).value
        }
    }

    @Test func aLateRegistrationCannotRefreshOrWarnAfterClosing() async throws {
        let model = ImproveModel(visits: ImproveVisits(tool: .codex), shown: [], clients: [:], reviews: ReviewCenter())
        let core = WatchCore(noHandle: .init())
        _ = try model.opened.open { core }
        core.start.withLock { $0 = .unavailable }
        let watching = Task { await model.watch() }
        let cleanup: Task<Void, Never>
        do {
            defer { core.release.signal() }
            try await core.waitForRegistration()
            cleanup = model.retire(after: nil)
        }
        await watching.value
        await cleanup.value
        #expect(core.reads.withLock { $0.isEmpty })
        #expect(model.changes.notice == nil)
    }

    @Test func onlyAFailedWatchTellsTheUser() async throws {
        let model = ConfigurationModel()
        let core = WatchCore(noHandle: .init())
        _ = try model.opened.open { core }
        for start in [WatchStart.started, .joined, .unavailable] {
            core.start.withLock { $0 = start }
            core.release.signal()
            await model.watch()
            if start == .unavailable {
                #expect(model.changes.notice?.isProblem == true)
            } else {
                #expect(model.changes.notice == nil)
            }
        }
    }

    @Test func aChangeAfterAProblemReplacesItWithAnOrdinaryNotice() {
        let changes = Changes()
        changes.say("problem", isProblem: true)
        changes.say("changed")
        #expect(changes.notice == Notice(text: "changed", isProblem: false))
    }
}

// Checks which copy request wins when reading the full text for the clipboard takes time.
import AppKit
import Testing

@testable import Layerglass

@MainActor @Suite(.serialized)
struct ClipboardTests {
    private struct Unreadable: Error {}

    @Test func theLatestCopyWinsWhenAnEarlierOneFinishesAfterIt() async throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let (gate, open) = AsyncStream.makeStream(of: Void.self)
        let (started, begin) = AsyncStream.makeStream(of: Void.self)
        let slow = Task {
            try await Clipboard.copy(to: board) {
                begin.finish()
                for await _ in gate {}
                return "slow"
            }
        }
        for await _ in started {}
        #expect(try await Clipboard.copy(to: board) { "fast" })
        open.finish()
        #expect(try await !slow.value)
        #expect(board.string(forType: .string) == "fast")
    }

    @Test func somethingCopiedElsewhereMeanwhileIsKept() async throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let copied = try await Clipboard.copy(to: board) {
            Clipboard.write("another app", to: board)
            return "slow"
        }
        #expect(!copied && board.string(forType: .string) == "another app")
    }

    @Test func aFailedReadIsNotReportedAfterSomethingElseWasCopied() async throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let copied = try await Clipboard.copy(to: board) {
            Clipboard.write("another app", to: board)
            throw Unreadable()
        }
        #expect(!copied && board.string(forType: .string) == "another app")
    }

    @Test func aFailedReadLeavesTheClipboardAlone() async {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        Clipboard.write("before", to: board)
        await #expect(throws: Unreadable.self) { try await Clipboard.copy(to: board) { throw Unreadable() } }
        #expect(board.string(forType: .string) == "before")
    }

    @Test func anUnrelatedStepCanChangeButReplacingTheSelectedStepKeepsTheClipboard() async throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        var versions = [1, 1]
        let selected = versions[0]
        let copied = try await Clipboard.copy(to: board, isCurrent: { versions[0] == selected }) {
            versions[1] += 1
            return "original"
        }
        #expect(copied)
        await #expect(throws: Clipboard.ContentChanged.self) {
            try await Clipboard.copy(to: board, isCurrent: { versions[0] == selected }) {
                versions[0] += 1
                return "replacement"
            }
        }
        #expect(board.string(forType: .string) == "original")
    }
}

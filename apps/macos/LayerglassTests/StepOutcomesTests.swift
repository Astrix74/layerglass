// Checks how requests to read timeline row outcomes are queued.
import Foundation
import Synchronization
import Testing

@testable import Layerglass

@MainActor
struct StepOutcomesTests {
    private final class Asked: Sendable {
        let batches = Mutex<[[UInt32]]>([])

        func read(_ steps: [UInt32]) -> [StepPreview] {
            batches.withLock { $0.append(steps) }
            return steps.map { StepPreview(step: $0, line: "line \($0)", lines: 1, facts: []) }
        }
    }

    private func step(_ number: UInt32, _ kind: StepKind = .command, revision: UInt64 = 0) -> SessionStep {
        SessionStep(
            number: number, turn: 0, kind: kind, tool: "", title: "", time: nil, duration: nil, status: .done, exitCode: nil,
            added: nil, removed: nil, files: 0, hasContent: true, subagent: nil, revision: revision)
    }

    private func settled(_ ready: () -> Bool) async {
        for _ in 0..<200 {
            if ready() { return }
            try? await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out reading the step preview")
    }

    @Test func rowsAreReadInSmallBatchesAndProseIsSkipped() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        outcomes.want(step(500, .reply), reader: asked.read)
        for number in 0..<UInt32(StepOutcomes.batch + 5) { outcomes.want(step(number), reader: asked.read) }
        await settled { outcomes.row(UInt32(StepOutcomes.batch + 4)).preview != nil }
        #expect(asked.batches.withLock { $0.map(\.count) } == [StepOutcomes.batch, 5])
        #expect(outcomes.row(0).preview?.line == "line 0")
        #expect(outcomes.row(500).preview == nil)
    }

    @Test func aRowThatLeavesBeforeItsTurnIsReadWhenItComesBack() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        outcomes.want(step(1), reader: asked.read)
        outcomes.want(step(2), reader: asked.read)
        outcomes.leave(1)
        await settled { outcomes.row(2).preview != nil }
        #expect(asked.batches.withLock { $0 } == [[2]])
        outcomes.want(step(1), reader: asked.read)
        await settled { outcomes.row(1).preview != nil }
        #expect(asked.batches.withLock { $0 } == [[2], [1]])
    }

    @Test func aRowThatCouldNotBeReadShowsNothingOldAndIsTriedAgain() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        outcomes.want(step(1), reader: asked.read)
        await settled { outcomes.row(1).preview != nil }
        outcomes.want(step(1, revision: 7)) { _ in [] }
        await settled { !outcomes.reading }
        #expect(outcomes.row(1).preview == nil)
        outcomes.want(step(1, revision: 7), reader: asked.read)
        await settled { outcomes.row(1).preview != nil }
        #expect(outcomes.row(1).preview?.line == "line 1")
    }

    @Test func theSameTitleAndKindDoNotKeepThePreviousRevisionsPreview() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        outcomes.want(step(1), reader: asked.read)
        await settled { outcomes.row(1).preview != nil }
        outcomes.want(step(1), reader: asked.read)
        outcomes.want(step(1, revision: 7), reader: asked.read)
        #expect(outcomes.row(1).preview == nil)
        await settled { !outcomes.reading }
        #expect(outcomes.row(1).preview?.line == "line 1")
        #expect(asked.batches.withLock { $0 } == [[1], [1]])
    }

    @Test func closingBeforeTheFirstBatchStartsSkipsTheRead() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        outcomes.want(step(1), reader: asked.read)
        outcomes.stop()
        await settled { !outcomes.reading }
        #expect(asked.batches.withLock { $0.isEmpty })
    }

    @Test func closingDuringAReadDiscardsItsResultAndCancelsQueuedRows() async {
        let (outcomes, asked) = (StepOutcomes(), Asked())
        let first = outcomes.row(1)
        let release = DispatchSemaphore(value: 0)
        outcomes.want(step(1)) { steps in
            let previews = asked.read(steps)
            release.wait()
            return previews
        }
        await settled { asked.batches.withLock { !$0.isEmpty } }
        outcomes.want(step(3), reader: asked.read)
        outcomes.stop()
        release.signal()
        await settled { !outcomes.reading }
        #expect(asked.batches.withLock { $0 } == [[1]])
        #expect(first.preview == nil && outcomes.row(1).preview == nil)
    }
}

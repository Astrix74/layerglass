// Read outcomes from the record only as timeline rows appear on screen. Batch rows that appear together so even
// sessions with thousands of steps require reads only for visible rows.
import Observation

/// One row's outcome. Only that row redraws when the read finishes.
@MainActor @Observable
final class StepOutcome {
    /// The step as it was when read. A later change triggers another read.
    @ObservationIgnored fileprivate var step: SessionStep?
    fileprivate(set) var preview: StepPreview?
}

/// Outcomes already read for a session.
@MainActor
final class StepOutcomes {
    /// Reads outcomes for the specified indices from the record in the background.
    typealias Reader = @Sendable ([UInt32]) -> [StepPreview]

    /// The maximum number of rows per read. Small batches limit how long search and the detail column have to wait.
    static let batch = 30

    private var rows: [UInt32: StepOutcome] = [:]
    private var waiting: [UInt32] = []
    private var reader: Reader?
    private(set) var reading = false
    private var generation = 0

    /// Keeps the same observable preview for each row so only that row updates when the read finishes.
    func row(_ number: UInt32) -> StepOutcome {
        if let row = rows[number] { return row }
        let row = StepOutcome()
        rows[number] = row
        return row
    }

    /// Requests the outcome for a visible row. Clears the old outcome first because a rewritten record may assign the
    /// same index to a different action.
    func want(_ step: SessionStep, reader: @escaping Reader) {
        let row = row(step.number)
        guard row.step != step else { return }
        row.preview = nil
        row.step = step
        guard step.writesResult else { return }
        if !waiting.contains(step.number) { waiting.append(step.number) }
        self.reader = reader
        guard !reading else { return }
        reading = true
        Task {
            await Task.yield()
            await read()
        }
    }

    /// Marks the row as offscreen. Skips a pending read if it hasn't started yet and queues it again when the row
    /// reappears.
    func leave(_ number: UInt32) {
        guard let index = waiting.firstIndex(of: number) else { return }
        waiting.remove(at: index)
        rows[number]?.step = nil
        rows[number]?.preview = nil
    }

    /// Discards queued and active batches when the session closes or a read fails.
    func stop() {
        generation += 1
        rows = [:]
        waiting = []
        reader = nil
    }

    /// Reads rows that appeared during the previous batch once that batch finishes. Discards a result if its step
    /// changed during the read.
    private func read() async {
        while !waiting.isEmpty, let reader {
            let current = generation
            let batch = Array(waiting.prefix(Self.batch))
            waiting.removeFirst(batch.count)
            let steps = batch.map { rows[$0]?.step }
            let found = await Task.detached(priority: .userInitiated) { reader(batch) }.value
            guard current == generation else { continue }
            let wanted = Dictionary(uniqueKeysWithValues: zip(batch, steps))
            let previews = Dictionary(found.map { ($0.step, $0) }) { first, _ in first }
            for (number, step) in wanted {
                guard let row = rows[number], let step, row.step == step else { continue }
                row.preview = previews[number]
                // The read returned nothing this time. Queue it again when the row reappears.
                if row.preview == nil { row.step = nil }
            }
        }
        reading = false
    }
}

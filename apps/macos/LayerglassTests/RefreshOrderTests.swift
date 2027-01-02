// Checks the order of configuration reads and report replacements. Reads don't wait for the main thread, but each
// subsequent read waits for the previous report to be installed.
import Foundation
import Testing

@testable import Layerglass

@MainActor struct RefreshOrderTests {
    /// The main thread redraws the window after a selection. Reading must begin during the redraw without waiting for
    /// it to finish.
    @Test func readingStartsWhileTheMainThreadIsBusy() async {
        let model = ConfigurationModel()
        let read = DispatchSemaphore(value: 0)
        var delivered = false
        model.inTurn {
            read.signal()
        } then: {
            delivered = true
        }
        // The main thread stops here. If the read has to queue on the main thread first, it will wait until the
        // timeout.
        #expect(holdMainThread(until: read))
        #expect(!delivered)
        await model.refreshing?.value
        #expect(delivered)
    }

    /// Blocks the main thread until a signal arrives. Returns false if there's no signal within 10 seconds.
    private func holdMainThread(until signal: DispatchSemaphore) -> Bool {
        signal.wait(timeout: .now() + 10) == .success
    }

    /// Each read starts only after the previous result is in place, so an older report can't arrive late and overwrite
    /// a newer one.
    @Test func theNextReadingWaitsForThePreviousDelivery() async {
        let model = ConfigurationModel()
        let steps = Steps()
        for name in ["first", "second"] {
            model.inTurn {
                steps.add("read \(name)")
            } then: {
                try? await Task.sleep(for: .milliseconds(20))
                steps.add("deliver \(name)")
            }
        }
        await model.refreshing?.value
        #expect(steps.all == ["read first", "deliver first", "read second", "deliver second"])
    }

    /// Records reads from the background thread and deliveries from the main thread.
    private final class Steps: @unchecked Sendable {
        /// Protects the array below.
        private let lock = NSLock()
        /// Steps recorded in the order they occurred.
        private var recorded: [String] = []
        /// All steps so far.
        var all: [String] { lock.withLock { recorded } }

        /// Records one step.
        func add(_ step: String) { lock.withLock { recorded.append(step) } }
    }
}

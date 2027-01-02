import Testing

@testable import Layerglass

@MainActor
struct ReviewLifetimeTests {
    @Test func anIdleApplicationCanQuitImmediately() {
        let center = ReviewCenter()
        #expect(!center.needsStop)
        #expect(center.stop() == nil)
    }

    @Test func stoppingWaitsForAnOperationEvenAfterItsWindowCloses() async {
        let center = ReviewCenter()
        let (began, signal) = AsyncStream<Void>.makeStream()
        var finish: CheckedContinuation<Void, Never>?
        center.submit {
            await withCheckedContinuation { continuation in
                finish = continuation
                signal.finish()
            }
        }
        for await _ in began {}
        let stopping = center.stop()
        #expect(stopping != nil && center.needsStop)
        let again = center.stop()
        #expect(again == stopping)
        finish?.resume()
        await again?.value
        #expect(center.needsStop)
    }

    @Test func aCancelledRowMayDisappearBeforeTheToolFinishes() {
        let state = ReviewSample.state(reviewing: true)
        #expect(state.runs.isEmpty && state.reviewing)
        #expect(!ReviewSample.state().reviewing)
    }
}

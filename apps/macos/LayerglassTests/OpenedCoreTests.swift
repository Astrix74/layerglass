// The core opens on a background thread and deactivates on the main thread. Cleanup runs exactly once in either order.
// These tests only open the core and read no configuration.
import Testing

@testable import Layerglass

struct OpenedCoreTests {
    private func make() throws -> Core { try Core(volumes: mountedVolumesForApp(), clients: [:]) }

    @Test func aCoreIsHandedBackForCleanupOnlyOnce() throws {
        let opened = OpenedCore()
        #expect(opened.core == nil)
        let core = try opened.open(make)
        #expect(opened.core === core)
        #expect(opened.retire() === core)
        #expect(opened.core == nil && opened.retire() == nil)
    }

    @Test func aWindowThatLeftBeforeOpeningNeverOpensACore() {
        let opened = OpenedCore()
        #expect(opened.retire() == nil)
        #expect(throws: CancellationError.self) {
            try opened.open {
                Issue.record("opened")
                return try make()
            }
        }
        #expect(opened.core == nil)
    }

    @Test func aWindowThatLeavesWhileOpeningDoesNotKeepTheCore() {
        let opened = OpenedCore()
        #expect(throws: CancellationError.self) {
            try opened.open {
                #expect(opened.retire() == nil)
                return try make()
            }
        }
        #expect(opened.core == nil)
    }
}

// The system preference watcher observes only keys the core registers. All notifications come from in-memory objects.
// The test creates no real `UserDefaults` domain.

import Foundation
import Synchronization
import Testing

@testable import Layerglass

@MainActor
struct SystemPreferenceWatcherTests {
    /// An in-memory KVO source whose field names match the fixed keys supplied by the core.
    private final class Preferences: NSObject {
        @objc dynamic var config_toml_base64: String?
        @objc dynamic var requirements_toml_base64: String?
        @objc dynamic var unrelated: String?
    }

    @Test func bothFixedKeysRequestRefreshAndOtherKeysDoNot() {
        let preferences = Preferences()
        let changes = Mutex(0)
        var domains: [String] = []
        let watchers = SystemPreferenceWatcher.start(
            unitTestHost: false,
            source: { domain in
                domains.append(domain)
                return preferences
            },
            changed: { changes.withLock { $0 += 1 } })
        #expect(domains == ["com.openai.codex"])
        #expect(watchers.count == 1)
        withExtendedLifetime(watchers) {
            preferences.config_toml_base64 = "first"
            #expect(changes.withLock { $0 } == 1)
            preferences.requirements_toml_base64 = "second"
            #expect(changes.withLock { $0 } == 2)
            preferences.unrelated = "third"
            #expect(changes.withLock { $0 } == 2)
        }
    }

    @Test func releasingWatchersStopsNotifications() {
        let preferences = Preferences()
        let changes = Mutex(0)
        var watchers = SystemPreferenceWatcher.start(
            unitTestHost: false, source: { _ in preferences },
            changed: { changes.withLock { $0 += 1 } })
        #expect(watchers.count == 1)
        watchers.removeAll()
        preferences.config_toml_base64 = "after removal"
        #expect(changes.withLock { $0 } == 0)
    }

    @Test func unitTestHostSkipsTheSystemDomain() {
        var requested = false
        let watchers = SystemPreferenceWatcher.start(
            unitTestHost: true,
            source: { _ in
                requested = true
                return Preferences()
            }, changed: {})
        #expect(!requested)
        #expect(watchers.isEmpty)
    }

    @Test func anUnavailableDomainCreatesNoWatcher() {
        let watchers = SystemPreferenceWatcher.start(
            unitTestHost: false, source: { _ in nil }, changed: {})
        #expect(watchers.isEmpty)
    }
}

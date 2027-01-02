// Watches system preference keys defined by the core. Changes trigger a rescan by the core, which reads and masks the
// values. Apple supports KVO for preference changes made by other processes (see
// https://developer.apple.com/documentation/foundation/userdefaults).

import Foundation

/// A key-value observer for one preference domain. ConfigurationModel retains it, and observation ends when the window
/// state is released.
final class SystemPreferenceWatcher: NSObject {
    /// The observed system preferences object. Tests inject an in-memory object.
    private let source: NSObject
    /// The fixed key names registered by the core. The watcher uses the same list to add and remove observers.
    private let keys: [String]
    /// A callback that asks the core to rescan. The system may call it on any thread.
    private let changed: @Sendable () -> Void

    /// Registers KVO for the fixed `keys` on `source` and calls `changed` when any key changes.
    private init(source: NSObject, keys: [String], changed: @escaping @Sendable () -> Void) {
        self.source = source
        self.keys = keys
        self.changed = changed
        super.init()
        for key in keys {
            source.addObserver(self, forKeyPath: key, options: [], context: nil)
        }
    }

    /// Creates observers for fixed domains in the regular app. Unit test hosts and temporary home folders skip system
    /// preferences. Tests can inject an in-memory object through `source`.
    static func start(
        unitTestHost: Bool,
        source: (String) -> NSObject? = { UserDefaults(suiteName: $0) },
        changed: @escaping @Sendable () -> Void
    ) -> [SystemPreferenceWatcher] {
        guard !unitTestHost else { return [] }
        return systemPreferenceKeys().compactMap { domain, keys in
            guard let preferences = source(domain) else { return nil }
            return SystemPreferenceWatcher(source: preferences, keys: keys, changed: changed)
        }
    }

    /// Notifies the caller when the system reports a change to a watched key. Observation options omit old and new
    /// values, and the callback never reads the changed content.
    override func observeValue(
        forKeyPath keyPath: String?, of object: Any?,
        change: [NSKeyValueChangeKey: Any]?, context: UnsafeMutableRawPointer?
    ) {
        changed()
    }

    /// Stops observing these keys so system changes no longer arrive after the window state is released.
    deinit {
        for key in keys {
            source.removeObserver(self, forKeyPath: key)
        }
    }
}

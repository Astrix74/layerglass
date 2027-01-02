// Configuration and Improve each watch their current core. When they share an existing watch, the core reuses its
// latest report.
import Foundation

/// A module that receives report changes. Once it stops, it ignores notifications from the old core.
@MainActor protocol ConfigurationWatching: AnyObject, Sendable {
    var opened: OpenedCore { get }
    var retired: Bool { get }
    var changes: Changes { get }

    /// Gets the updated report from the core.
    func refresh()
}

extension ConfigurationWatching {
    /// Changes can slip through between the first read and the start of the watch. Reads the configuration again when
    /// starting a new watch or when watching is unavailable.
    func watch() async {
        guard !retired, let core = opened.core else { return }
        let listener = ConfigurationWatch(model: self)
        let start = await withFileWatcherPriority { core.watch(listener: listener) }
        guard !retired, opened.core === core else { return }
        switch start {
        case .joined: return
        case .started: break
        case .unavailable:
            changes.say(
                String(localized: "Can't watch for file changes. Layerglass reads again when you return to it"), isProblem: true)
        }
        await Task.detached(priority: .utility) { core.lookAgain() }.value
    }
}

/// The core owns the listener, which holds only a weak reference to the module in the window.
private final class ConfigurationWatch: ChangeListener {
    private weak let model: (any ConfigurationWatching)?

    /// Routes changes to the current browsing session.
    init(model: any ConfigurationWatching) {
        self.model = model
    }

    /// Asks the active module to refresh on the main thread.
    func changed() {
        Task { @MainActor [weak model] in
            guard let model, !model.retired else { return }
            model.refresh()
        }
    }
}

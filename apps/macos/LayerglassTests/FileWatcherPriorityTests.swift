// When the user clicks to add or remove a directory, resetting FSEvents should run at the watcher thread's default
// priority.

import Foundation
import Testing

@testable import Layerglass

struct FileWatcherPriorityTests {
    @Test func reconfiguringTheWatcherUsesDefaultPriorityFromAUserInitiatedTask() async {
        let priority = await Task.detached(priority: .userInitiated) {
            await withFileWatcherPriority { qos_class_self().rawValue }
        }.value
        #expect(priority == QOS_CLASS_DEFAULT.rawValue)
    }
}

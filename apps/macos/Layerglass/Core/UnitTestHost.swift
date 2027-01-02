// Unit tests run in the app process. The app, preferences, and configuration module all check here before reading so
// tests never touch real files on this Mac.
import Foundation

/// Whether this process hosts unit tests. UI tests launch the app separately with a fictional home folder and don't
/// count.
enum UnitTestHost {
    /// Xcode sets this environment variable when running unit tests. Release builds contain no unit tests, so the
    /// result is always false.
    #if DEBUG
    static let active = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
    #else
    static let active = false
    #endif
}

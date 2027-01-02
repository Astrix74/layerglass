// Tests reading and recovering preferences in an isolated home folder. Checks results only through system windows and
// preference fixtures.
import XCTest

final class ModuleTests: XCTestCase {
    private let patience: TimeInterval = 20
    private let preferences = "Library/Application Support/io.github.astrix74.layerglass/preferences.json"

    @MainActor private func control(_ app: XCUIApplication, _ identifier: String) -> XCUIElement {
        app.descendants(matching: .any)[identifier].firstMatch
    }

    /// The app opens normally with a corrupt preferences file. Reading leaves it untouched. The next time the user
    /// changes a selection, the app moves it aside before saving a new file.
    @MainActor func testDamagedPreferencesFallBackToDefaultsAndAreSetAside() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("{", to: preferences, for: app)
        app.launch()
        XCTAssertTrue(control(app, "kind:summary").waitForExistence(timeout: patience))
        XCTAssertFalse(control(app, "settings:retry").exists)
        let file = try TestEnvironment.home(of: app).appendingPathComponent(preferences)
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "{")
        app.selectTool("Codex")
        XCTAssertTrue(isSoon { (try? String(contentsOf: file, encoding: .utf8))?.contains("codex") == true })
        XCTAssertEqual(try String(contentsOf: file.appendingPathExtension("unreadable"), encoding: .utf8), "{")
    }

    /// An inaccessible preferences location mustn't look like first use. Once access is restored, clicking Retry lets
    /// the user continue.
    @MainActor func testUnavailablePreferencesCanBeRetried() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("{}", to: preferences, for: app)
        let file = try TestEnvironment.home(of: app).appendingPathComponent(preferences)
        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: file.path)
        app.launch()
        XCTAssertTrue(control(app, "settings:retry").waitForExistence(timeout: patience))
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        control(app, "settings:retry").click()
        XCTAssertTrue(control(app, "kind:summary").waitForExistence(timeout: patience))
    }
}

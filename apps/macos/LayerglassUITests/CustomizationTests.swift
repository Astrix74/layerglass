// The Release build uses personal settings from a temporary home folder. The Swift bridge checks administrator policies
// in an isolated system root.
import XCTest

final class CustomizationTests: XCTestCase {
    @MainActor
    func testChangingHookPolicyKeepsItsSourceAndRefreshesTheReason() throws {
        continueAfterFailure = false
        let app = try TestEnvironment.app(for: self)
        let settings = ".claude/settings.json"
        let file = try TestEnvironment.home(of: app).appendingPathComponent(settings)
        let original = try String(contentsOf: file, encoding: .utf8)
        var values = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(original.utf8)) as? [String: Any])
        values["disableAllHooks"] = true
        let disabled = try JSONSerialization.data(withJSONObject: values, options: .sortedKeys)
        try TestEnvironment.write(String(decoding: disabled, as: UTF8.self), to: settings, for: app)
        app.launch()
        let hooks = app.descendants(matching: .any).matching(identifier: "kind:hooks").firstMatch
        XCTAssertTrue(hooks.waitForExistence(timeout: 20))
        hooks.click()
        let row = app.buttons["row:notify.sh"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        XCTAssertTrue(row.label.contains("Doesn't run"))
        row.click()
        let reason = app.showing("disableAllHooks is on in the settings")
        XCTAssertTrue(reason.waitForExistence(timeout: 10))
        try TestEnvironment.write(original, to: settings, for: app)
        XCTAssertTrue(reason.waitForNonExistence(timeout: 15))
        XCTAssertTrue(isSoon { row.exists && !row.label.contains("Doesn't run") })
    }
}

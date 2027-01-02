// When local Git information is insufficient, both settings and MCP show that trust is unconfirmed. The file watcher
// triggers a new check after the index is deleted.

import XCTest

final class LocalTrustTests: XCTestCase {
    /// The time allowed for the core scan, file watcher, and interface update.
    private let patience: TimeInterval = 20

    /// Locates an element by its stable UI ID.
    @MainActor private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    @MainActor
    func testUnknownLocalPermissionsAndApprovalRecoverAfterTheIndexChanges() throws {
        let app = try TestEnvironment.app(for: self)
        let home = try TestEnvironment.home(of: app)
        let parent = home.appendingPathComponent("repo/parent").path
        let child = home.appendingPathComponent("repo/parent/child").path
        let records: [String: Any] = [
            "projects": [
                parent: ["hasTrustDialogAccepted": true],
                child: ["hasTrustDialogAccepted": false, "lastSessionId": "fixture"],
            ]
        ]
        let encoded = try JSONSerialization.data(withJSONObject: records, options: [.sortedKeys])
        try TestEnvironment.write(String(decoding: encoded, as: UTF8.self), to: ".claude.json", for: app)
        try TestEnvironment.write("", to: "repo/.git/config", for: app)
        try TestEnvironment.write("invalid-index", to: "repo/.git/index", for: app)
        try TestEnvironment.write("{}", to: "repo/parent/child/.claude/settings.json", for: app)
        try TestEnvironment.write(
            #"{"permissions":{"allow":["Read"]},"enableAllProjectMcpServers":true}"#,
            to: "repo/.claude/settings.local.json", for: app)
        try TestEnvironment.write(
            #"{"mcpServers":{"server":{"command":"example"}}}"#,
            to: "repo/parent/child/.mcp.json", for: app)
        app.launch()
        app.selectProject("child")
        element(app, "kind:settings").click()
        XCTAssertTrue(app.staticTexts["Unable to confirm"].firstMatch.waitForExistence(timeout: patience))
        // The personal configuration declares a permission with the same name. Select the project-local source to check
        // the declaration affected by the corrupt index.
        let localPermission = app.descendants(matching: .any)
            .matching(identifier: "row:permissions.allow")
            .matching(NSPredicate(format: "label CONTAINS %@", "Local")).firstMatch
        XCTAssertTrue(localPermission.waitForExistence(timeout: patience))
        localPermission.click()
        XCTAssertTrue(app.buttons["Close (Esc)"].waitForExistence(timeout: patience))
        XCTAssertTrue(
            app.staticTexts["Git metadata is invalid, so this setting's effect is unknown"].firstMatch.waitForExistence(timeout: patience))
        app.typeKey(.escape, modifierFlags: [])
        element(app, "kind:mcp").click()
        let row = element(app, "row:server")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(row.label.contains("Status unknown"))

        // A repository with no index yet has no tracked files. After the temporary corrupt index is removed, the local
        // approval and permission both meet their conditions again.
        try FileManager.default.removeItem(at: home.appendingPathComponent("repo/.git/index"))
        XCTAssertTrue(isSoon { !row.label.contains("Status unknown") })
        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:permissions.allow").waitForExistence(timeout: patience))
        XCTAssertFalse(app.staticTexts["Unable to confirm"].exists)
    }
}

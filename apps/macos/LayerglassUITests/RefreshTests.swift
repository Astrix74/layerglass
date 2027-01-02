// Changes the temporary configuration externally while the app runs. Checks automatic updates to skill descriptions and
// change notices, recovery after corrupt settings are repaired, and dismissal of the project page when its directory
// disappears.

import XCTest

final class RefreshTests: XCTestCase {
    /// The time limit for the initial read and notification of external changes.
    let patience: TimeInterval = 20

    /// Locates an element in the window by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Preserves file identity and checks the in-place refresh of instructions without imports in a real window. A
    /// change notice alone isn't enough.
    @MainActor
    func testInPlaceInstructionEditUpdatesTheOpenDocument() throws {
        let app = try TestEnvironment.app(for: self)
        let file = try TestEnvironment.home(of: app).appendingPathComponent(".claude/CLAUDE.md")
        let original = "# Orchard before edit\n"
        let revised = "# Orchard after edit\n"
        try original.write(to: file, atomically: false, encoding: .utf8)
        let before = try FileManager.default.attributesOfItem(atPath: file.path)
        app.launch()
        let category = element(app, "kind:claudeMd")
        XCTAssertTrue(category.waitForExistence(timeout: patience))
        category.click()
        let row = element(app, "row:CLAUDE.md")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        row.click()
        let document = app.textViews.firstMatch
        XCTAssertTrue(document.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { (document.value as? String)?.contains("# Orchard before edit") == true })
        let writer = try FileHandle(forWritingTo: file)
        try writer.write(contentsOf: Data(revised.utf8))
        try writer.truncate(atOffset: UInt64(revised.utf8.count))
        try writer.close()
        let after = try FileManager.default.attributesOfItem(atPath: file.path)
        XCTAssertEqual(try XCTUnwrap(before[.systemFileNumber] as? NSNumber), after[.systemFileNumber] as? NSNumber)
        XCTAssertTrue(isSoon { (document.value as? String)?.contains("# Orchard after edit") == true })
        XCTAssertTrue(row.label.contains("Orchard after edit"))
        XCTAssertFalse(app.showing("Orchard before edit").exists)
        keepScreenshot(app, "refreshed-instruction")
    }

    @MainActor
    func testAnEditedFileIsReadAgainAndTheBottomSaysWhichFileChanged() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        XCTAssertTrue(element(app, "row:deploy").waitForExistence(timeout: patience))
        // Change the skill description on disk while the app is running.
        let skill = try TestEnvironment.home(of: app).appendingPathComponent(".claude/skills/deploy/SKILL.md")
        let text = try String(contentsOf: skill, encoding: .utf8)
        try text.replacingOccurrences(of: "to the test server", with: "to the staging server")
            .write(to: skill, atomically: true, encoding: .utf8)
        let toast = element(app, "toast")
        XCTAssertTrue(toast.waitForExistence(timeout: patience))
        // The change notice appears as a single element in the accessibility tree. Its value supplies the text.
        let message = (toast.value as? String) ?? toast.label
        XCTAssertTrue(message.contains("skills/deploy/SKILL.md changed"), message)
        XCTAssertTrue(element(app, "row:deploy").label.contains("staging"), element(app, "row:deploy").label)
        keepScreenshot(app, "refresh-changed")
    }

    @MainActor
    func testABrokenSettingsFileSaysSoAndItsKeysComeBackOnceItIsFixed() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        // Remove the first comma from the temporary settings file to cause a parse error.
        let settings = try TestEnvironment.home(of: app).appendingPathComponent(".claude/settings.json")
        let good = try String(contentsOf: settings, encoding: .utf8)
        let comma = try XCTUnwrap(good.range(of: ","), "the fake settings file has more than one key")
        try good.replacingCharacters(in: comma, with: "").write(to: settings, atomically: true, encoding: .utf8)
        // If reading fails, the card should show where the failure occurred and the rest of the interface should remain
        // usable.
        let showWhere = app.buttons["Show where"].firstMatch
        XCTAssertTrue(showWhere.waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "row:model").exists)
        keepScreenshot(app, "refresh-broken")
        // Restoring the comma should make the settings keys reappear automatically.
        try good.write(to: settings, atomically: true, encoding: .utf8)
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        XCTAssertFalse(app.buttons["Show where"].exists)
    }

    @MainActor
    func testBrokenCodexProjectConfigurationCanBeOpenedAndClearsAfterRepair() throws {
        let app = try TestEnvironment.app(for: self)
        let source = "work/app/.codex/config.toml"
        try TestEnvironment.write("model = [\n", to: source, for: app)
        app.launch()
        app.selectProject("app")
        app.selectTool("Codex")
        let configuration = element(app, "kind:codexConfig")
        XCTAssertTrue(configuration.waitForExistence(timeout: patience))
        configuration.click()
        let issues = app.images.matching(NSPredicate(format: "label == %@", "Configuration issues")).firstMatch
        let whereError = app.buttons["Show where"].firstMatch
        XCTAssertTrue(whereError.waitForExistence(timeout: patience))
        XCTAssertTrue(issues.exists)
        keepScreenshot(app, "project-config-diagnosis")
        whereError.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        keepScreenshot(app, "project-config-diagnosis-source")
        try TestEnvironment.write("model = \"repaired\"\n", to: source, for: app)
        expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: whereError)
        waitForExpectations(timeout: patience)
        XCTAssertFalse(issues.exists)
        let model = element(app, "row:model")
        XCTAssertTrue(model.waitForExistence(timeout: patience))
        XCTAssertTrue(model.label.contains("repaired"), model.label)
        XCTAssertFalse(app.staticTexts["Project configuration is unavailable or its trust is unconfirmed."].exists)
    }

    @MainActor
    func testRequiredHookScriptShowsTheDeclarationAndClearsWhenRestored() throws {
        let app = try TestEnvironment.app(for: self)
        let script = ".claude/hooks/diagnostic-fixture.py"
        let home = try TestEnvironment.home(of: app)
        let command = "python3 '\(home.appendingPathComponent(script).path)'"
        let config: [String: Any] = ["hooks": ["PreToolUse": [["hooks": [["type": "command", "command": command]]]]]]
        let text = try JSONSerialization.data(withJSONObject: config, options: .prettyPrinted)
        try TestEnvironment.write(String(decoding: text, as: UTF8.self), to: ".claude/settings.json", for: app)
        app.launch()
        app.selectTool("Claude Code")
        let hooks = element(app, "kind:hooks")
        XCTAssertTrue(hooks.waitForExistence(timeout: patience))
        hooks.click()
        let row = element(app, "row:diagnostic-fixture.py")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(row.label.contains("File not found"))
        row.click()
        let source = element(app, "diagnostic:source").firstMatch
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        source.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        keepScreenshot(app, "hook-diagnostic-declaration")
        try TestEnvironment.write("print('fixture')\n", to: script, for: app)
        XCTAssertTrue(isSoon { !row.label.contains("File not found") })
    }

    @MainActor
    func testAProjectWhoseFolderIsGoneLosesItsPageAndItsTab() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        app.selectProject("app")
        XCTAssertTrue(element(app, "project-title:app").waitForExistence(timeout: patience))
        // Remove the project's temporary directory while its page is open.
        try FileManager.default.removeItem(at: TestEnvironment.home(of: app).appendingPathComponent("work/app"))
        // Check that the project page disappears without an error and the scope picker remains available.
        let gone = NSPredicate(format: "exists == false")
        expectation(for: gone, evaluatedWith: element(app, "project-title:app"))
        waitForExpectations(timeout: patience)
        XCTAssertFalse(element(app, "project:app").exists)
        XCTAssertTrue(element(app, "scope:choose").exists)
        XCTAssertFalse(app.showing("This project isn't in the setups on screen").exists)
        keepScreenshot(app, "refresh-project-gone")
    }
}

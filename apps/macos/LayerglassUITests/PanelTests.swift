// Opens details from the list and checks fields, original text, source lines, scripts, credential display, and back
// navigation. Saves window screenshots at each step.

import XCTest

final class PanelTests: XCTestCase {
    /// The time limit for the initial read and for a file to open.
    let patience: TimeInterval = 20

    /// Locates an element by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Finds the first element in the window containing the specified text.
    @MainActor
    private func text(_ app: XCUIApplication, containing text: String) -> XCUIElement {
        app.showing(text)
    }

    @MainActor
    func testAnItemOpensWithItsTextAndItsImportsOpenAfterIt() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(element(app, "row:CLAUDE.md").waitForExistence(timeout: patience))
        element(app, "row:CLAUDE.md").click()
        // The file body should appear in the detail column.
        XCTAssertTrue(text(app, containing: "The home folder Layerglass's UI tests read").waitForExistence(timeout: patience))
        keepScreenshot(app, "panel-claude-md")
        // Click the import source in the detail view to append the new destination to history. The button appears as a
        // link in the accessibility tree.
        app.links["@~/.claude/policy.md"].firstMatch.click()
        XCTAssertTrue(text(app, containing: "Small commits, tests first").waitForExistence(timeout: patience))
        keepScreenshot(app, "panel-import")
    }

    @MainActor
    func testASettingsKeyOpensItsWholeFileAtItsLine() throws {
        let app = try TestEnvironment.app(for: self)
        // Generate a long settings file with its last key on line 86 so the key starts outside the viewport.
        let filler = (1...80).map { "    \"FILLER_\($0)\": \"x\"," }.joined(separator: "\n")
        try TestEnvironment.write(
            """
            {
              "model": "opus",
              "env": {
            \(filler)
                "GITHUB_TOKEN": "not-a-real-token-synthetic"
              },
              "outputStyle": "concise"
            }

            """, to: ".claude/settings.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        element(app, "row:outputStyle").click()
        let written = app.links["settings.json, line 86"]
        XCTAssertTrue(written.waitForExistence(timeout: patience))
        keepScreenshot(app, "panel-setting")
        written.click()
        // Opening the source should scroll the marked line into view instead of starting at the top of the file.
        let marked = element(app, "file:marked")
        XCTAssertTrue(marked.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { app.mainWindow.frame.contains(marked.frame) }, "line 86 is on screen")
        // First use a known line to verify that the query can find content inside the text view.
        XCTAssertTrue(text(app, containing: "\"FILLER_80\"").exists)
        // Check both the text view's value and all accessibility labels.
        try app.requireMask("not-a-real-token-synthetic")
        keepScreenshot(app, "panel-whole-file")
    }

    @MainActor
    func testARevealedValueIsMaskedAgainOnceAnotherItemOpens() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        element(app, "row:env").click()
        _ = try app.revealFixtureToken(timeout: patience)
        XCTAssertTrue(isSoon { app.displaysValue("not-a-real-token-synthetic") })
        // After switching items and returning, a value the user manually revealed should be masked again.
        element(app, "row:model").click()
        element(app, "row:env").click()
        XCTAssertTrue(app.buttons["Show the value"].firstMatch.waitForExistence(timeout: patience))
        try app.requireMask("not-a-real-token-synthetic")
        keepScreenshot(app, "panel-masked-again")
    }

    @MainActor
    func testAHookShowsTheScriptItRuns() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:hooks").waitForExistence(timeout: patience))
        element(app, "kind:hooks").click()
        // The hook row leads with the name of the script the command actually references.
        element(app, "row:notify.sh").click()
        let source = element(app, "hook:source")
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        XCTAssertFalse(text(app, containing: "session started").exists)
        source.click()
        XCTAssertTrue(text(app, containing: "session started").waitForExistence(timeout: patience))
        keepScreenshot(app, "panel-hook")
    }

    /// When `user-invocable` is false, manually typing a slash command with the same name won't invoke this skill.
    @MainActor
    func testAClaudeOnlySkillDoesNotRecommendASlashCommand() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            "---\nname: background-only\ndescription: Internal context\nuser-invocable: false\n---\nContext",
            to: ".claude/skills/background-only/SKILL.md", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        let row = element(app, "row:background-only")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        row.click()
        XCTAssertTrue(app.staticTexts["user-invocable"].firstMatch.waitForExistence(timeout: patience))
        XCTAssertFalse(app.staticTexts["/background-only"].firstMatch.exists)
    }

    @MainActor
    func testASkillShowsItsFolderAndFields() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        element(app, "row:deploy").click()
        XCTAssertTrue(app.staticTexts["/deploy"].waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "tree:ship.sh").exists)
        keepScreenshot(app, "panel-skill")
    }

    @MainActor
    func testTheKeysStillWorkAfterClickingInAFilesText() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:hooks").waitForExistence(timeout: patience))
        element(app, "kind:hooks").click()
        element(app, "row:notify.sh").click()
        let source = element(app, "hook:source")
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        XCTAssertFalse(text(app, containing: "session started").exists)
        source.click()
        // Click the text view containing the script body to give it keyboard focus.
        let script = app.textViews.firstMatch
        XCTAssertTrue(script.waitForExistence(timeout: patience))
        script.click()
        // With focus in the body, ⌘K should still open search and Escape should close it.
        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience), "⌘K opens search from inside the text")
        // Search already has focus. Send the keystroke to the window as a user would, then wait for the search field to
        // disappear.
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !field.exists }, "Esc closes search from inside the text")
        // Focus returns to the body. Select all and copy without another click, then press Escape to close the detail
        // view.
        NSPasteboard.general.clearContents()
        app.typeKey("a", modifierFlags: .command)
        app.typeKey("c", modifierFlags: .command)
        XCTAssertTrue(
            isSoon { NSPasteboard.general.string(forType: .string)?.contains("session started") == true }, "focus returns to the text")
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !script.exists }, "Esc closes the panel from inside the text")
    }
}

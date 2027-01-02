// Both tools have recorded work/app. Check project kinds, the order in which instructions load, settings merges and
// override sources, search destinations, and tool switching. Save screenshots at each step.

import XCTest

final class ProjectPageTests: XCTestCase {
    /// The time limit for the initial read and for the project page to appear.
    let patience: TimeInterval = 20

    /// Finds an element by its stable accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    @MainActor
    func testImportedAgentsFileHasOneActiveRowEvenAfterAnExcludedAlias() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("@skip.md\n@AGENTS.md\n", to: "work/app/CLAUDE.md", for: app)
        try TestEnvironment.write("# Shared instructions\n", to: "work/app/AGENTS.md", for: app)
        try TestEnvironment.write("---\npaths: [\"**\"]\n---\n# Inherited\n", to: "work/.claude/rules/.team.md", for: app)
        try TestEnvironment.link("work/app/skip.md", to: "work/app/AGENTS.md", for: app)
        try TestEnvironment.write(#"{"claudeMdExcludes":["**/skip.md"]}"#, to: "work/app/.claude/settings.json", for: app)
        app.launch()
        app.selectProject("app")
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(app.staticTexts["Expected at session start"].waitForExistence(timeout: patience))
        let rows = app.descendants(matching: .any).matching(identifier: "row:AGENTS.md")
        XCTAssertTrue(rows.firstMatch.waitForExistence(timeout: patience))
        XCTAssertEqual(rows.count, 1)
        XCTAssertFalse(element(app, "row:skip.md").exists)
        XCTAssertTrue(element(app, "row:.team.md").exists)
        rows.firstMatch.click()
        XCTAssertTrue(app.showing("Shared instructions").waitForExistence(timeout: patience))
        XCTAssertFalse(app.showing("Not selected by configuration").exists)
        keepScreenshot(app, "project-imported-agents")
    }

    @MainActor
    func testAProjectReadsItsInstructionsInOrderAndAddsUpItsSettings() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        app.selectProject("app")
        // Kinds appear under the project, with CLAUDE.md files in reading order.
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(app.staticTexts["Expected at session start"].waitForExistence(timeout: patience))
        keepScreenshot(app, "project-claude-md")

        element(app, "kind:settings").click()
        let model = element(app, "row:model")
        XCTAssertTrue(model.waitForExistence(timeout: patience))
        // The project-local setting sonnet overrides the personal setting opus. Both appear in one accessibility row
        // with the personal value struck through.
        XCTAssertTrue(model.label.contains("sonnet") && model.label.contains("opus"), model.label)
        keepScreenshot(app, "project-settings")

        element(app, "row:model").click()
        XCTAssertTrue(app.staticTexts["Overrides"].waitForExistence(timeout: patience))
        keepScreenshot(app, "project-key")
    }

    @MainActor
    func testOverviewProjectSourceSearchAndReturn() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        app.outlines.staticTexts["Overview"].click()
        XCTAssertTrue(element(app, "overview:claudeCode").waitForExistence(timeout: patience))
        element(app, "overview:claudeCode").click()
        app.selectProject("app")
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        let row = element(app, "row:model")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(row.label.contains("sonnet"), row.label)
        row.click()
        let source = app.links["settings.local.json, line 1"]
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        source.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        keepScreenshot(app, "config-acceptance-source")

        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        field.typeText("tests first")
        let match = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Small commits, tests first")).firstMatch
        XCTAssertTrue(match.waitForExistence(timeout: patience))
        match.click()
        XCTAssertTrue(app.showing("Working agreement").waitForExistence(timeout: patience))
        keepScreenshot(app, "config-acceptance-search")

        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(row.label.contains("sonnet"), row.label)
        keepScreenshot(app, "config-acceptance-return")
    }

    // Bridge acceptance checks cover administrator configuration in a temporary system root. Real-window tests leave
    // system files untouched.
    @MainActor
    func testAKeyWrittenInSeveralPlacesIsFoundOnItsOneMergedRow() throws {
        let app = try TestEnvironment.app(for: self)
        // Project settings also declare a model, which the local sonnet value ultimately overrides.
        try TestEnvironment.write("{ \"model\": \"haiku\" }\n", to: "work/app/.claude/settings.json", for: app)
        app.launch()
        app.selectProject("app")
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        // Search for the overridden model declaration in project settings.
        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        // Use the declared value to distinguish results with the same name and reveal this source.
        field.typeText("model haiku")
        let overridden = app.buttons.matching(
            NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", "model", "· Project")
        ).firstMatch
        XCTAssertTrue(overridden.waitForExistence(timeout: patience))
        overridden.click()
        XCTAssertTrue(app.staticTexts["Overridden by"].waitForExistence(timeout: patience))
        // Opening the search result should lead to the project's single merged row.
        XCTAssertTrue(element(app, "row:model").isSelected)
        keepScreenshot(app, "project-overridden")
    }

    @MainActor
    func testAProjectSwitchesToTheOtherToolThatRecordedIt() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        app.selectProject("app")
        app.selectTool("Codex")
        XCTAssertTrue(element(app, "kind:codexInstructions").waitForExistence(timeout: patience))
        keepScreenshot(app, "project-codex")
    }
}

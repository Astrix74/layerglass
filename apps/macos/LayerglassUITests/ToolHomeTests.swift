// Visits each page for the five tools whose configuration comes from files. Each kind lists its own content, servers
// show a command or address, and secrets start masked. The project page lists project and personal items together and
// identifies which overrides which. Saves a screenshot of each page for visual review.

import XCTest

final class ToolHomeTests: XCTestCase {
    /// The time limit for the initial scan and for the page to appear.
    let patience: TimeInterval = 20

    /// Locates an element by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Opens a kind and waits for the specified item to appear.
    @MainActor
    @discardableResult
    private func open(_ app: XCUIApplication, kind: String, row: String) -> XCUIElement {
        let page = element(app, "kind:\(kind)")
        XCTAssertTrue(page.waitForExistence(timeout: patience), kind)
        page.click()
        let line = element(app, "row:\(row)")
        XCTAssertTrue(line.waitForExistence(timeout: patience), "\(kind) › \(row)")
        return line
    }

    /// Opens each kind in turn, then inspects the details of a skill, a hook (when a matcher is specified), a settings
    /// key, and a server.
    @MainActor
    private func walk(_ home: ToolHome) throws {
        let app = try home.app(for: self)
        app.launch()
        app.selectTool(home.name)
        for (kind, row) in home.rows {
            open(app, kind: kind, row: row)
            try app.requireMask(ToolHome.token)
            keepScreenshot(app, "\(home.name)-\(kind)")
        }

        // The description next to the title uses the tool's own wording and appears only when the user clicks to expand
        // it.
        XCTAssertFalse(app.showing("Official docs").exists)
        app.buttons["kind:about"].click()
        XCTAssertTrue(app.showing("Official docs").waitForExistence(timeout: patience))
        XCTAssertTrue(app.showing("Verify in the original tool").exists)
        keepScreenshot(app, "\(home.name)-about")
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !app.showing("Official docs").exists })

        // Expanding the skill folder reveals its supporting materials alongside SKILL.md.
        open(app, kind: "skills", row: "review").click()
        XCTAssertTrue(element(app, "tree:SKILL.md").waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "tree:references").exists)
        keepScreenshot(app, "\(home.name)-skill")

        if let matcher = home.hookMatcher {
            let hook = open(app, kind: "hooks", row: "check.sh")
            XCTAssertTrue(app.staticTexts["PreToolUse"].exists)
            XCTAssertTrue(hook.label.contains("Configured matcher \(matcher)"), hook.label)
            XCTAssertTrue(hook.label.contains("Personal · ~/"), hook.label)
            hook.click()
            let command = app.buttons["hook:action"]
            XCTAssertTrue(command.waitForExistence(timeout: patience))
            command.click()
            XCTAssertTrue(app.showing("/hooks/check.sh").waitForExistence(timeout: patience))
            element(app, "hook:source").click()
            XCTAssertTrue(app.textViews.firstMatch.waitForExistence(timeout: patience))
            keepScreenshot(app, "\(home.name)-hook")
        }

        let setting = open(app, kind: "settings", row: home.setting)
        for heading in home.headings {
            XCTAssertTrue(app.staticTexts[heading].firstMatch.exists, heading)
        }
        // Keys without descriptions still appear, with a single explanation in the subheading. OpenClaw rejects the
        // entire configuration if it encounters an unknown key, so its fixture omits such keys.
        if home.headings.contains("Keys not in the docs") {
            let unknown = element(app, "row:typo_key")
            XCTAssertTrue(unknown.exists)
            XCTAssertFalse(unknown.label.contains("Not checked"), unknown.label)
        }
        setting.click()
        XCTAssertTrue(app.links.firstMatch.waitForExistence(timeout: patience))
        keepScreenshot(app, "\(home.name)-setting")

        // Open the file containing the key and check that the description also appears beside the key.
        app.links.matching(NSPredicate(format: "label CONTAINS %@", " line")).firstMatch.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        XCTAssertTrue(app.textViews.firstMatch.buttons.firstMatch.waitForExistence(timeout: patience))
        keepScreenshot(app, "\(home.name)-setting-lines")

        let docs = open(app, kind: "mcp", row: "docs")
        XCTAssertTrue(docs.label.contains("npx -y docs-mcp"), docs.label)
        XCTAssertTrue(docs.label.contains("Local process"), docs.label)
        let team = element(app, "row:team")
        XCTAssertTrue(team.label.contains("https://example.invalid/mcp"), team.label)
        XCTAssertTrue(team.label.contains("Remote"), team.label)
        docs.click()
        XCTAssertTrue(app.showing("DOCS_TOKEN").waitForExistence(timeout: patience))
        // Configuration alone can't establish whether the server is online. The detail view explains how to check in
        // this tool.
        app.buttons["detail:verification"].click()
        XCTAssertTrue(element(app, "detail:guidance").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(home.name)-server")

        // The secret appears only after a click. The location link opens the lines that declare this server.
        _ = try app.revealFixtureToken(timeout: patience)
        XCTAssertTrue(isSoon { app.displaysValue(ToolHome.token) })
        let place = app.links.matching(NSPredicate(format: "label CONTAINS %@", " line")).firstMatch
        XCTAssertTrue(place.waitForExistence(timeout: patience))
        place.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(home.name)-server-lines")
    }

    /// Opens each kind on the project page in turn. Both skills with the same name appear, and the overridden one is
    /// marked. Ends on the settings page.
    @MainActor
    private func walkProject(_ home: ToolHome) throws -> XCUIApplication {
        let app = try home.app(for: self)
        app.launch()
        app.selectProject("app")
        app.selectTool(home.name)
        for (kind, row) in home.projectRows {
            open(app, kind: kind, row: row)
            try app.requireMask(ToolHome.token)
            keepScreenshot(app, "\(home.name)-project-\(kind)")
            if kind == "skills" {
                let reviews = app.descendants(matching: .any).matching(identifier: "row:review")
                XCTAssertEqual(reviews.count, 2)
                XCTAssertEqual(reviews.matching(NSPredicate(format: "label CONTAINS %@", "Overridden")).count, 1)
            }
        }
        return app
    }

    @MainActor
    func testOpenCode() throws { try walk(.openCode) }

    @MainActor
    func testKimiCode() throws { try walk(.kimiCode) }

    @MainActor
    func testZCode() throws { try walk(.zCode) }

    @MainActor
    func testOpenClaw() throws { try walk(.openClaw) }

    @MainActor
    func testAntigravity() throws { try walk(.antigravity) }

    @MainActor
    func testOpenCodeProject() throws {
        let app = try walkProject(.openCode)
        let team = element(app, "row:providers.team")
        XCTAssertTrue(team.label.contains("Project") && team.label.contains("Personal"), team.label)
        let unknown = element(app, "row:typo_here")
        XCTAssertTrue(unknown.label.contains("Not in the docs"), unknown.label)
        // The project model overrides the personal model. Both values remain visible.
        let model = element(app, "row:model")
        XCTAssertTrue(model.label.contains("synthetic/small") && model.label.contains("synthetic/large"), model.label)
        model.click()
        XCTAssertTrue(app.staticTexts["Overrides"].waitForExistence(timeout: patience))
        XCTAssertTrue(app.staticTexts["synthetic/large"].exists)
        keepScreenshot(app, "OpenCode-project-key")
    }

    @MainActor
    func testKimiCodeProject() throws {
        let app = try walkProject(.kimiCode)
        // The project isn't trusted in Kimi Code, so its own server won't start.
        XCTAssertTrue(app.showing("only after you trust it in Kimi Code").exists)
    }

    @MainActor
    func testZCodeProject() throws {
        let app = try walkProject(.zCode)
        // Each configuration controls its own hooks. Both switch values appear.
        let hooks = element(app, "row:hooks.enabled")
        XCTAssertTrue(hooks.label.contains("false · true"), hooks.label)
    }

    @MainActor
    func testAntigravityProject() throws { _ = try walkProject(.antigravity) }
}

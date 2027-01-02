// Checks that the app launches from a temporary home folder and supports both interface languages. Uses a distinct
// server address to verify the original configuration. The tool menu lists only tools the app actually found.

import XCTest

final class LaunchTests: XCTestCase {
    /// The time limit for the initial scan and delivery of data to the window.
    let patience: TimeInterval = 20

    /// Alternates between Overview, Source files, and kind pages. Each time, VoiceOver should find and activate only
    /// the current page.
    @MainActor
    func testOnlyTheCurrentPageRespondsAfterRevisitingSources() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let home = app.buttons["overview:health:claudeCode"].firstMatch
        let file = app.buttons["file:settings.json"].firstMatch
        let item = app.buttons["row:notes"].firstMatch
        XCTAssertTrue(home.waitForExistence(timeout: patience))
        for _ in 0..<2 {
            app.descendants(matching: .any)["kind:allFiles"].firstMatch.click()
            XCTAssertTrue(file.waitForExistence(timeout: patience))
            // The settings file is at the end of this directory tree. Let the system scroll to the row first and check
            // the hit area once the file opens.
            file.click()
            XCTAssertTrue(app.showing("\"outputStyle\"").waitForExistence(timeout: patience))
            XCTAssertTrue(file.isHittable)
            XCTAssertFalse(home.exists)
            app.descendants(matching: .any)["kind:mcp"].firstMatch.click()
            XCTAssertTrue(item.waitForExistence(timeout: patience))
            XCTAssertFalse(file.exists)
            XCTAssertFalse(home.exists)
            app.descendants(matching: .any)["kind:summary"].firstMatch.click()
            XCTAssertTrue(home.waitForExistence(timeout: patience))
            XCTAssertTrue(home.isHittable)
            XCTAssertFalse(file.exists)
            XCTAssertFalse(item.exists)
        }
    }

    @MainActor
    func testTheAppReadsTheTestEnvironmentItIsGiven() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        // The app should open at Overview for This Mac. Opening the tool's personal configuration page should reveal
        // the gateway from the temporary configuration.
        XCTAssertTrue(app.buttons["overview:claudeCode:~/.claude"].waitForExistence(timeout: patience))
        XCTAssertTrue(app.showing("gateway.example.test").waitForExistence(timeout: patience))
        // Projects used in the base fixture should appear in the scope picker.
        app.selectProject("app")
    }

    @MainActor
    func testMenuHidesToolsWithoutConfigurationOrInstallationEvidence() throws {
        let app = try TestEnvironment.app(for: self)
        let system = try TestEnvironment.home(of: app).deletingLastPathComponent().appendingPathComponent("system")
        try FileManager.default.createDirectory(at: system, withIntermediateDirectories: true)
        app.launchEnvironment["LAYERGLASS_TEST_SYSTEM_ROOT"] = system.path
        try FileManager.default.removeItem(at: TestEnvironment.home(of: app).appendingPathComponent(".codex"))
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode:~/.claude"].waitForExistence(timeout: patience))
        app.toolMenu.click()
        XCTAssertTrue(app.menuItems["Claude Code"].firstMatch.waitForExistence(timeout: patience))
        XCTAssertFalse(app.menuItems["Codex"].firstMatch.exists)
        app.typeKey(.escape, modifierFlags: [])
    }

    @MainActor
    func testOverviewCardsLeadToToolPagesAndBackWorks() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode:~/.claude"].waitForExistence(timeout: patience))
        app.selectTool("Codex")
        let codex = app.buttons["overview:codex"]
        XCTAssertTrue(codex.waitForExistence(timeout: patience))
        XCTAssertFalse(app.buttons["overview:claudeCode"].exists)
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(app.buttons["overview:claudeCode"].waitForExistence(timeout: patience))
    }

    /// Collapsing affects only the tree on the left. Expanding restores the current page, and navigation outside the
    /// sidebar can still reveal a new page.
    @MainActor
    func testConfigurationGroupOnlyHidesItsChildren() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.link(".agents/skills/deploy", to: ".claude/skills/deploy", for: app)
        app.launch()
        let group = app.descendants(matching: .any).matching(identifier: "module:configuration").firstMatch
        let child = app.descendants(matching: .any).matching(identifier: "kind:mcp").firstMatch
        let page = app.buttons["overview:claudeCode"]
        XCTAssertTrue(child.waitForExistence(timeout: patience))
        XCTAssertTrue(group.isHittable)
        // Only modules can collapse. The heading and source divider mustn't become two extra blank parent rows.
        let arrows = app.outlines.firstMatch.descendants(matching: .disclosureTriangle)
        XCTAssertEqual(arrows.count, 2)
        arrows.firstMatch.click()
        XCTAssertTrue(child.waitForNonExistence(timeout: patience))
        XCTAssertTrue(page.isHittable)
        app.typeKey("s", modifierFlags: [.command, .control])
        XCTAssertTrue(group.waitForNonExistence(timeout: patience))
        app.typeKey("s", modifierFlags: [.command, .control])
        XCTAssertTrue(group.waitForExistence(timeout: patience))
        XCTAssertFalse(child.exists)
        group.click()
        XCTAssertTrue(child.waitForExistence(timeout: patience))
        group.click()
        XCTAssertTrue(child.waitForNonExistence(timeout: patience))
        app.selectTool("Codex")
        XCTAssertTrue(app.buttons["overview:codex"].waitForExistence(timeout: patience))
        let codex = app.descendants(matching: .any).matching(identifier: "kind:codexMcp").firstMatch
        XCTAssertTrue(codex.waitForExistence(timeout: patience))
        XCTAssertEqual(arrows.count, 2)
        // One keystroke should move directly from Sharing to the first kind.
        app.selectTool("Claude Code")
        XCTAssertTrue(child.waitForExistence(timeout: patience))
        app.descendants(matching: .any)["kind:shared"].firstMatch.click()
        let sharing = app.showing("Expected to apply in multiple tools")
        XCTAssertTrue(sharing.waitForExistence(timeout: patience))
        app.typeKey(.downArrow, modifierFlags: [])
        let row = app.descendants(matching: .any)["row:CLAUDE.md"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        app.typeKey(.upArrow, modifierFlags: [])
        XCTAssertTrue(sharing.waitForExistence(timeout: patience))
    }

    /// When sidebar rows are reused in the same position, the native selection should still move to the corresponding
    /// kind for the selected tool.
    @MainActor
    func testSwitchingToolKeepsSelectionOnTheCorrespondingMCPRow() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let initial = app.descendants(matching: .any)["kind:mcp"].firstMatch
        XCTAssertTrue(initial.waitForExistence(timeout: patience))
        initial.click()
        XCTAssertTrue(app.buttons["row:notes"].firstMatch.waitForExistence(timeout: patience))
        for (tool, kind, row, old) in [("Codex", "codexMcp", "docs", "mcp"), ("Claude Code", "mcp", "notes", "codexMcp")] {
            app.selectTool(tool)
            let selected = app.outlines.firstMatch.outlineRows.containing(.staticText, identifier: "kind:\(kind)").firstMatch
            XCTAssertTrue(isSoon { selected.exists && selected.isSelected })
            XCTAssertTrue(app.buttons["row:\(row)"].firstMatch.waitForExistence(timeout: patience))
            XCTAssertFalse(app.outlines.firstMatch.staticTexts["kind:\(old)"].exists)
        }
    }

    @MainActor
    func testToolbarAndKeyboardToggleTheSidebarWithoutChangingTheTool() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let toolbar = app.toolbars.firstMatch
        let toggle = toolbar.buttons["sidebar:toggle"]
        XCTAssertTrue(toggle.waitForExistence(timeout: patience))
        XCTAssertTrue(toolbar.buttons["scope:choose"].exists)
        XCTAssertTrue(toolbar.buttons["settings:open"].exists)
        app.selectTool("Codex")
        let page = app.buttons["overview:codex"]
        XCTAssertTrue(page.waitForExistence(timeout: patience))
        let sidebar = app.outlines.firstMatch
        XCTAssertTrue(sidebar.exists)
        // The project and tool sit side by side. The tool remains directly accessible in the toolbar when the sidebar
        // collapses.
        let scope = toolbar.buttons["scope:choose"]
        let firstTool = app.toolMenu
        XCTAssertTrue(firstTool.exists)
        XCTAssertGreaterThanOrEqual(firstTool.frame.minX, scope.frame.maxX)
        XCTAssertLessThan(firstTool.frame.minX - scope.frame.maxX, 60)
        toggle.click()
        XCTAssertTrue(sidebar.waitForNonExistence(timeout: patience))
        XCTAssertTrue(firstTool.isHittable)
        XCTAssertTrue(page.exists)
        app.typeKey("s", modifierFlags: [.command, .control])
        XCTAssertTrue(sidebar.waitForExistence(timeout: patience))
        XCTAssertTrue(firstTool.isHittable)
        XCTAssertTrue(page.exists)
        app.typeKey("w", modifierFlags: .command)
        XCTAssertTrue(app.windows.firstMatch.waitForNonExistence(timeout: patience))
    }

    @MainActor
    func testTheShellSpeaksChinese() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode:~/.claude"].waitForExistence(timeout: patience))
        XCTAssertTrue(app.outlines.staticTexts["概览"].exists)
        XCTAssertTrue(app.buttons["scope:choose"].exists)
    }
}

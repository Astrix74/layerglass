// Checks the sidebar, the project picker, search, and detail view in a native window with the large configuration from
// `BusyHome`.

import XCTest

final class BusyHomeTests: XCTestCase {
    /// The time limit for the initial read and for pages to open.
    let patience: TimeInterval = 20

    /// Finds an element in the window by its stable accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Choose two projects in the toolbar, go back, check that Search is available, then go forward.
    @MainActor
    func testProjectSelectorAndHistoryPreserveSearch() throws {
        let app = try BusyHome.app(for: self)
        app.launch()
        app.selectProject("documentation-site")
        app.selectProject("cedar-erp")
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(element(app, "project-title:documentation-site").waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "search:open").isHittable)
        app.typeKey("]", modifierFlags: .command)
        XCTAssertTrue(element(app, "project-title:cedar-erp").waitForExistence(timeout: patience))
    }

    @MainActor
    func testAFolderAToolOnlyHasOnRecordIsNotAProject() throws {
        continueAfterFailure = false
        let app = try BusyHome.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        // Search by name for a previously used directory. Opening the best match should lead to its project page.
        element(app, "search:open").click()
        var field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        // Projects fall outside the default This Mac scope. Project pages should match only after the user explicitly
        // widens the search.
        element(app, "search:all").click()
        field.typeText("cedar-erp")
        XCTAssertEqual(field.value as? String, "cedar-erp")
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "cedar-erp")).firstMatch
                .waitForExistence(timeout: patience), "a used folder is found")
        field.typeText("\r")
        XCTAssertTrue(field.waitForNonExistence(timeout: patience), "the project search closes")
        XCTAssertTrue(element(app, "project-title:cedar-erp").waitForExistence(timeout: patience), "a used folder is a project")
        // A directory with only a registration entry can match in the configuration text but can't have a project page
        // of its own.
        element(app, "search:open").click()
        field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        field.typeText("scratch-07")
        XCTAssertEqual(field.value as? String, "scratch-07")
        XCTAssertTrue(app.showing(".claude.json").waitForExistence(timeout: patience), "the record is found in the file")
        field.typeText("\r")
        XCTAssertTrue(field.waitForNonExistence(timeout: patience), "the file search closes")
        XCTAssertFalse(element(app, "project-title:scratch-07").waitForExistence(timeout: 2), "an unused folder has no page")
        // Check that the sidebar shows no row for the registered but unused directory.
        app.outlines.firstMatch.scroll(byDeltaX: 0, deltaY: -4000)
        XCTAssertFalse(element(app, "project:scratch-07").exists)
        keepScreenshot(app, "busy-sidebar-end")
    }

    /// Walks through the large configuration in a Chinese-language window in dark mode and saves screenshots.
    /// Assertions cover previously observed layout and navigation issues.
    @MainActor
    func testEveryScreenOnABusyHome() throws {
        continueAfterFailure = false
        let app = try BusyHome.app(for: self, language: "zh-Hans")
        try TestEnvironment.write(
            "{ \"appearance\": \"dark\" }\n",
            to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience), "the tool page")
        keepScreenshot(app, "walk-01-tool")

        element(app, "kind:skills").click()
        XCTAssertTrue(element(app, "row:deploy").waitForExistence(timeout: patience), "the skills")
        keepScreenshot(app, "walk-02-skills")

        element(app, "kind:hooks").click()
        let hook = element(app, "row:claude-hook.sh")
        XCTAssertTrue(hook.waitForExistence(timeout: patience), "the long command's row leads with the script on this Mac")
        XCTAssertTrue(app.staticTexts["会话开始或恢复时"].exists)
        XCTAssertTrue(app.staticTexts["SessionStart"].exists)
        XCTAssertTrue(hook.label.contains("匹配项不限"))
        XCTAssertTrue(hook.label.contains("个人设置"))
        XCTAssertFalse(hook.label.contains("${OSTYPE-}"), "the shell wrapper is reserved for the detail panel")
        let guardScript = element(app, "row:pre_tool_use_guard.py")
        XCTAssertTrue(guardScript.waitForExistence(timeout: patience))
        XCTAssertTrue(guardScript.label.contains("匹配项 Bash"))
        keepScreenshot(app, "walk-03-hooks")
        hook.click()
        let fullCommand = app.buttons["hook:action"]
        XCTAssertTrue(fullCommand.waitForExistence(timeout: patience))
        XCTAssertFalse(app.showing("command -p cat").exists, "the command is collapsed at first")
        fullCommand.click()
        XCTAssertTrue(app.showing("command -p cat").waitForExistence(timeout: patience), "the end of the command is shown")
        keepScreenshot(app, "walk-hook-command")
        fullCommand.click()
        let source = element(app, "hook:source")
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        XCTAssertFalse(app.buttons["整份文件"].firstMatch.exists, "source starts collapsed")
        source.click()
        XCTAssertTrue(app.buttons["整份文件"].firstMatch.waitForExistence(timeout: patience), "the script in the panel")
        keepScreenshot(app, "walk-04-hook-panel")
        app.buttons["整份文件"].firstMatch.click()
        XCTAssertTrue(element(app, "panel:back").waitForExistence(timeout: patience), "the whole file")
        keepScreenshot(app, "walk-05-whole-file")
        app.buttons["铺满"].firstMatch.click()
        keepScreenshot(app, "walk-06-filled")
        app.buttons["还原"].firstMatch.click()

        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:env").waitForExistence(timeout: patience), "the settings")
        element(app, "row:env").click()
        keepScreenshot(app, "walk-07-settings-env")

        element(app, "kind:allFiles").click()
        XCTAssertTrue(element(app, "file:settings.json").waitForExistence(timeout: patience), "all files")
        keepScreenshot(app, "walk-08-all-files")

        // Check the project page, instructions, and Source files in order.
        app.selectProject("documentation-site")
        // Wait for the project data before selecting instructions in the sidebar.
        let instructions = app.mainWindow.outlines.firstMatch.descendants(matching: .any)
            .matching(identifier: "kind:claudeMd").firstMatch
        XCTAssertTrue(isSoon { instructions.exists && instructions.isHittable })
        instructions.click()
        XCTAssertTrue(element(app, "row:CLAUDE.md").waitForExistence(timeout: patience), "the project page")
        keepScreenshot(app, "walk-09-project")
        element(app, "kind:allFiles").click()
        keepScreenshot(app, "walk-10-project-files")

        // Scroll to the bottom of the sidebar.
        app.outlines.firstMatch.scroll(byDeltaX: 0, deltaY: -4000)
        keepScreenshot(app, "walk-11-sidebar-end")
        app.outlines.firstMatch.scroll(byDeltaX: 0, deltaY: 8000)

        app.outlines.staticTexts["概览"].click()
        XCTAssertTrue(element(app, "overview:health:claudeCode").waitForExistence(timeout: patience), "the overview")
        keepScreenshot(app, "walk-12-overview")

        element(app, "search:open").click()
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience), "the search box")
        field.typeText("hook")
        // Find hooks by triggering event. Multiple declarations of the same long command should appear under their
        // respective events.
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "PreToolUse · Bash")).firstMatch
                .waitForExistence(timeout: patience), "a hook found by its event")
        keepScreenshot(app, "walk-13-search")
        field.typeKey(.escape, modifierFlags: [])

        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience), "the settings window")
        keepScreenshot(app, "walk-14-settings-window")
    }
}

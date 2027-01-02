// Opens a fictional session from the list in a real window. Checks the timeline, filters, body, changed files, loaded
// rules, and subagent. Also verifies that switching modules preserves the scope.
import XCTest

final class SessionTests: XCTestCase {
    private let patience: TimeInterval = 20
    private let coupon = "session:Add a coupon code to the checkout page"
    private let notes = "session:Tidy the notes"

    @MainActor private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    @MainActor private func click(_ app: XCUIApplication, _ id: String, line: UInt = #line) {
        let target = element(app, id)
        XCTAssertTrue(target.waitForExistence(timeout: patience), id, line: line)
        if target.exists { target.click() }
    }

    @MainActor private func shows(_ app: XCUIApplication, _ text: String, line: UInt = #line) {
        XCTAssertTrue(app.showing(text).waitForExistence(timeout: patience), text, line: line)
    }

    /// Launches the app and opens the session list.
    @MainActor private func openSessions(language: String = "en") throws -> XCUIApplication {
        let app = try SessionHome.app(for: self, language: language)
        app.launch()
        click(app, "module:improve")
        XCTAssertTrue(element(app, "sessions:count").waitForExistence(timeout: patience))
        return app
    }

    @MainActor func testChangingTheSetupReloadsSessionsOnlyForTheChosenDirectory() throws {
        let app = try SessionHome.app(for: self)
        try TestEnvironment.write("export CLAUDE_CONFIG_DIR=\"$HOME/orca\"\n", to: ".zshrc", for: app)
        try TestEnvironment.write("{}", to: "orca/settings.json", for: app)
        app.launch()
        click(app, "module:improve")
        let row = element(app, coupon)
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        for path in ["~/.claude", "~/orca", "~/.claude"] {
            click(app, "sessions:setup")
            let item = app.menuItems[path]
            XCTAssertTrue(item.waitForExistence(timeout: patience))
            item.click()
            if path == "~/orca" {
                shows(app, "No sessions here")
                XCTAssertFalse(row.exists)
            } else {
                XCTAssertTrue(row.waitForExistence(timeout: patience))
            }
        }
    }

    @MainActor func testAnnotationsSeparateTheSelectionAndTheComment() throws {
        let app = try SessionHome.app(for: self)
        try SessionHome.addAnnotations(for: app)
        app.launch()
        click(app, "module:improve")
        click(app, "session:Revise the scope")
        let turn = element(app, "turn:0")
        XCTAssertTrue(turn.waitForExistence(timeout: patience))
        XCTAssertTrue(["Apply to all projects", "Only for checkout", "Annotation 1"].allSatisfy(turn.label.contains), turn.label)
        XCTAssertFalse(turn.label.contains("Each item contains"))
        XCTAssertFalse(turn.label.contains("codex-annotation"))
        // A single-turn session opens expanded. Collapsing it leaves the first annotation and reply summary visible.
        // Expand it again to see the remaining annotations.
        let reply = element(app, "step:0")
        XCTAssertTrue(reply.waitForExistence(timeout: patience))
        click(app, "turn:0")
        XCTAssertTrue(reply.waitForNonExistence(timeout: patience))
        XCTAssertTrue(turn.label.contains("Only for checkout"))
        XCTAssertFalse(turn.label.contains("Leave other rules alone"))
        click(app, "turn:0")
        guard reply.waitForExistence(timeout: patience) else { return XCTFail("Missing reply") }
        XCTAssertTrue(turn.label.contains("Leave other rules alone"), turn.label)
        XCTAssertTrue(reply.label.contains("Annotation 1"), reply.label)
        XCTAssertFalse(reply.label.contains("codex-annotation"))
        keepScreenshot(app, "annotation")
    }

    @MainActor func testTheTimelineShowsWhatTheAgentDidAndHidesKeys() throws {
        let app = try openSessions()
        let row = element(app, coupon)
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(["/work/app", "coupon", "claude-opus · 1 subagent"].allSatisfy(row.label.contains), row.label)
        keepScreenshot(app, "sessions")
        click(app, coupon)
        XCTAssertTrue(element(app, "session:view").waitForExistence(timeout: patience))
        shows(app, "Also cover the empty code")
        XCTAssertFalse(element(app, "step:2").exists)
        click(app, "turn:0")
        XCTAssertTrue(element(app, "step:2").waitForExistence(timeout: patience))
        let command = element(app, "step:2")
        XCTAssertTrue(isSoon { ["pnpm test checkout", "Exit code 1", " lines"].allSatisfy(command.label.contains) }, command.label)
        keepScreenshot(app, "session-timeline")
        click(app, "step:2")
        shows(app, "FAIL checkout")
        shows(app, "Run the checkout tests")
        try app.windows.firstMatch.requireMask(SessionHome.secret)
        keepScreenshot(app, "session-command")
        click(app, "step:1")
        shows(app, "+ const coupon = 3")
        shows(app, "pnpm lint --fix")
        shows(app, "2 files checked")
        keepScreenshot(app, "session-edit")
        click(app, "panel:close")
        XCTAssertTrue(isSoon { !self.element(app, "panel:close").exists })
    }

    /// Opening the detail view narrows the session column to its minimum width. The right edges of the last tab and the
    /// filter button below it still line up.
    @MainActor func testTheViewTabsFitTheNarrowestPage() throws {
        let app = try SessionHome.app(for: self)
        try TestEnvironment.setWindow(width: 1_100, height: 740, for: app)
        app.launch()
        click(app, "module:improve")
        click(app, coupon)
        click(app, "turn:0")
        click(app, "step:2")
        shows(app, "FAIL checkout")
        let last = element(app, "session:view").radioButtons["Session info"]
        XCTAssertTrue(last.waitForExistence(timeout: patience))
        XCTAssertLessThanOrEqual(last.frame.maxX, element(app, "session:filter").frame.maxX + 1)
        keepScreenshot(app, "session-narrow")
        last.click()
        XCTAssertTrue(element(app, "session:figures").waitForExistence(timeout: patience))
    }

    /// When the changed file count reaches two digits, the Chinese labels no longer fit the narrowest session column
    /// and the tabs switch to a pop-up menu.
    @MainActor func testTheViewTabsBecomeAMenuWhenTheyDoNotFit() throws {
        let app = try SessionHome.app(for: self, language: "zh-Hans")
        try SessionHome.addEdits(12, for: app)
        try TestEnvironment.setWindow(width: 1_100, height: 740, for: app)
        app.launch()
        click(app, "module:improve")
        click(app, "session:Rename the total")
        let view = element(app, "session:view")
        XCTAssertTrue(view.radioButtons["改动的文件 12"].waitForExistence(timeout: patience))
        // A single-turn session opens expanded.
        click(app, "step:1")
        shows(app, "+ const sum = 1")
        XCTAssertTrue(isSoon { !view.radioButtons["改动的文件 12"].exists && view.displaysValue("时间线") })
        XCTAssertLessThanOrEqual(view.frame.maxX, element(app, "session:filter").frame.maxX + 1)
        keepScreenshot(app, "session-narrow-menu")
        view.click()
        app.menuItems["会话信息"].firstMatch.click()
        XCTAssertTrue(element(app, "session:figures").waitForExistence(timeout: patience))
    }

    @MainActor func testTheSessionPanelKeepsItsStepAcrossWidthChanges() throws {
        let app = try openSessions()
        click(app, coupon)
        click(app, "turn:0")
        click(app, "step:2")
        shows(app, "FAIL checkout")
        let fill = element(app, "panel:fill")
        let edge = element(app, "panel:edge")
        XCTAssertTrue(edge.waitForExistence(timeout: patience))
        fill.doubleClick()
        XCTAssertTrue(isSoon { edge.exists && fill.exists })
        shows(app, "FAIL checkout")
        let before = edge.frame.midX
        let drag = edge.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        drag.click(forDuration: 0.2, thenDragTo: drag.withOffset(CGVector(dx: 40, dy: 0)))
        XCTAssertTrue(isSoon { abs(edge.frame.midX - before - 40) <= 2 })
        shows(app, "FAIL checkout")

        let window = app.mainWindow
        let right = window.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5)).withOffset(CGVector(dx: -1, dy: 0))
        right.click(forDuration: 0.2, thenDragTo: right.withOffset(CGVector(dx: 880 - window.frame.width, dy: 0)))
        XCTAssertTrue(isSoon { !edge.exists && !fill.exists })
        shows(app, "FAIL checkout")
        click(app, "panel:close")
        XCTAssertTrue(element(app, "step:2").waitForExistence(timeout: patience))
    }

    @MainActor func testALongOutputIsCopiedAndShownInFull() throws {
        let app = try SessionHome.app(for: self)
        try SessionHome.addLongOutput(for: app)
        app.launch()
        click(app, "module:improve")
        click(app, "session:Print every line")
        click(app, "step:0")
        NSPasteboard.general.clearContents()
        click(app, "panel:copy:1")
        XCTAssertTrue(isSoon { NSPasteboard.general.string(forType: .string)?.contains(SessionHome.lastLine) == true })
        let output = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.6))
        // The timeline row also contains the last line. Include the preceding line in the search to match only the
        // detail view.
        let (more, last) = (element(app, "panel:whole"), app.showing("line\n" + SessionHome.lastLine))
        for _ in 0..<60 where !more.exists || !more.isHittable { output.scroll(byDeltaX: 0, deltaY: -6000) }
        XCTAssertFalse(last.exists)
        click(app, "panel:whole")
        XCTAssertTrue(more.waitForNonExistence(timeout: patience))
        for _ in 0..<60 where !last.exists { output.scroll(byDeltaX: 0, deltaY: -6000) }
        XCTAssertTrue(last.exists)
    }

    @MainActor func testSessionHeaderShowsItsFolderOnlyForThisMac() throws {
        let app = try openSessions()
        click(app, coupon)
        let folder = element(app, "session:folder")
        XCTAssertTrue(folder.waitForExistence(timeout: patience))
        XCTAssertTrue(folder.displaysValue("/work/app"))
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(element(app, notes).waitForExistence(timeout: patience))
        app.chooseProjectInPicker("app")
        XCTAssertTrue(element(app, notes).waitForNonExistence(timeout: patience))
        click(app, coupon)
        XCTAssertTrue(element(app, "session:view").waitForExistence(timeout: patience))
        XCTAssertFalse(folder.exists)
    }

    @MainActor func testAFilterLeavesOnlyMatchingSteps() throws {
        let app = try openSessions()
        click(app, coupon)
        click(app, "session:filter")
        app.menuItems["Failures"].firstMatch.click()
        XCTAssertTrue(element(app, "step:2").waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "step:1").exists)
        XCTAssertFalse(app.showing("Also cover the empty code").exists)
    }

    @MainActor func testFilesRulesAndSubagentsOpenFromTheirOwnViews() throws {
        let app = try openSessions()
        click(app, coupon)
        let views = element(app, "session:view")
        XCTAssertTrue(views.waitForExistence(timeout: patience))
        views.radioButtons["Files 1"].click()
        click(app, "file:pricing.ts")
        shows(app, "+ const coupon = 3")
        keepScreenshot(app, "session-files")
        views.radioButtons["Rules 1"].click()
        shows(app, "Changed since")
        click(app, "rule:CLAUDE.md")
        shows(app, "An older rule.")
        keepScreenshot(app, "session-rules")
        views.radioButtons["Session info"].click()
        XCTAssertTrue(element(app, "session:figures").waitForExistence(timeout: patience))
        keepScreenshot(app, "session-info")
        click(app, "session:Count the callers")
        shows(app, "There are three.")
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(app.showing("Also cover the empty code").waitForExistence(timeout: patience))
    }

    @MainActor func testTheProjectStaysSelectedWhenSwitchingModules() throws {
        let app = try SessionHome.app(for: self)
        app.launch()
        app.selectProject("app")
        click(app, "module:improve")
        XCTAssertTrue(element(app, coupon).waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, notes).exists)
        app.selectTool("Codex")
        click(app, "kind:summary")
        XCTAssertTrue(element(app, "project-title:app").waitForExistence(timeout: patience))
        XCTAssertTrue(app.toolMenu.label.contains("Codex") || app.toolMenu.value as? String == "Codex")
    }

    @MainActor func testOneClickReturnsToTheListFromAnOpenSessionAndFromTheOtherModule() throws {
        let app = try openSessions()
        for leaving in [false, true] {
            click(app, coupon)
            XCTAssertTrue(element(app, "session:view").waitForExistence(timeout: patience))
            if leaving {
                click(app, "kind:skills")
                XCTAssertTrue(isSoon { !self.element(app, "session:view").exists })
            }
            click(app, "improve:sessions")
            XCTAssertTrue(element(app, coupon).waitForExistence(timeout: patience))
            XCTAssertFalse(element(app, "session:view").exists)
        }
    }

    @MainActor func testAnOpenSessionPicksUpNewMessagesWhenReturning() throws {
        let app = try openSessions()
        click(app, notes)
        XCTAssertTrue(element(app, "session:view").waitForExistence(timeout: patience))
        try SessionHome.continueNotes(for: app)
        XCUIApplication(bundleIdentifier: "com.apple.finder").activate()
        app.activate()
        shows(app, "Sort them by date")
    }

    @MainActor func testALostSessionReplacesTheFilledPanelAndFindWorksAfterRecovery() throws {
        let app = try openSessions()
        click(app, coupon)
        click(app, "turn:0")
        click(app, "step:2")
        shows(app, "FAIL checkout")
        click(app, "panel:fill")
        XCTAssertTrue(app.buttons["Restore"].firstMatch.waitForExistence(timeout: patience))

        let file = try TestEnvironment.home(of: app).appendingPathComponent(".claude/projects/-work-app/11111111-aaaa.jsonl")
        let saved = file.appendingPathExtension("saved")
        let finder = XCUIApplication(bundleIdentifier: "com.apple.finder")
        finder.activate()
        try FileManager.default.moveItem(at: file, to: saved)
        app.activate()
        shows(app, "Couldn’t read this session")
        XCTAssertFalse(element(app, "panel:close").exists)
        XCTAssertFalse(element(app, "session:view").exists)
        XCTAssertFalse(element(app, "session:search").exists)
        let find = element(app, "search:open")
        XCTAssertTrue(find.exists && !find.isEnabled)

        finder.activate()
        try FileManager.default.moveItem(at: saved, to: file)
        app.activate()
        XCTAssertTrue(element(app, "session:search").waitForExistence(timeout: patience))
        XCTAssertTrue(find.isEnabled)
        app.typeKey("k", modifierFlags: .command)
        app.typeText("empty")
        XCTAssertTrue(isSoon { self.element(app, "session:search").displaysValue("empty") })
    }

    @MainActor func testSearchFocusesTheTitleFilter() throws {
        let app = try openSessions()
        XCTAssertTrue(element(app, notes).waitForExistence(timeout: patience))
        app.typeKey("k", modifierFlags: .command)
        // Both sessions use a branch named coupon. Search for a word that appears only in the title.
        app.typeText("checkout")
        XCTAssertTrue(isSoon { !self.element(app, self.notes).exists })
        XCTAssertTrue(element(app, coupon).exists)
        click(app, coupon)
        XCTAssertTrue(element(app, "session:search").waitForExistence(timeout: patience))
        app.typeKey("k", modifierFlags: .command)
        app.typeText("empty")
        XCTAssertTrue(isSoon { self.element(app, "session:search").displaysValue("empty") })
    }

    @MainActor func testSessionsReadInSimplifiedChinese() throws {
        let app = try openSessions(language: "zh-Hans")
        click(app, coupon)
        shows(app, "会话信息")
        click(app, "turn:0")
        shows(app, "失败")
        keepScreenshot(app, "session-zh")
        element(app, "session:view").radioButtons["会话信息"].click()
        shows(app, "开始时间")
        shows(app, "结束时间")
        XCTAssertTrue(isSoon { app.staticTexts.matching(.showing("2026年")).count >= 3 })
        XCTAssertFalse(app.showing("/2026").exists)
        keepScreenshot(app, "session-info-zh")
    }
}

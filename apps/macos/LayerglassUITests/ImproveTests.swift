import AppKit
import XCTest

@MainActor
final class ImproveTests: XCTestCase {
    private let timeout: TimeInterval = 20
    private let check = "session-check:\(ReviewHome.coupon)"
    private let suggestion = "suggestion:\(ReviewHome.title)"
    private let result = "result:\(ReviewHome.title)"

    private func start(
        _ mode: String = "normal", language: String = "en", dark: Bool = false, prepare: (XCUIApplication) throws -> Void = { _ in }
    ) throws -> XCUIApplication {
        let app = try ReviewHome.app(for: self, mode: mode, language: language)
        try prepare(app)
        if dark {
            try TestEnvironment.write(
                #"{"appearance":"dark"}"#,
                to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        }
        app.launch()
        click(app, "module:improve")
        wait(app, check)
        return app
    }

    /// Opens Improve with ⌘2 using only the keyboard. Tab can reach buttons and checkboxes only when Keyboard
    /// Navigation is enabled in System Settings. Launch arguments can't replace that setting.
    private func startWithKeyboard(prepare: (XCUIApplication) throws -> Void = { _ in }) throws -> XCUIApplication {
        XCTAssertTrue(NSApplication.shared.isFullKeyboardAccessEnabled, "Turn on Keyboard navigation in System Settings")
        let app = try ReviewHome.app(for: self, mode: "normal", language: "en")
        try prepare(app)
        app.launch()
        wait(app, "module:improve")
        app.typeKey("2", modifierFlags: .command)
        wait(app, check)
        return app
    }

    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func wait(_ app: XCUIApplication, _ id: String, line: UInt = #line) {
        XCTAssertTrue(element(app, id).waitForExistence(timeout: timeout), id, line: line)
    }

    private func click(_ app: XCUIApplication, _ id: String, line: UInt = #line) {
        let target = element(app, id)
        guard target.waitForExistence(timeout: timeout), isSoon({ target.isEnabled }) else {
            return XCTFail("Cannot activate \(id)", line: line)
        }
        target.click()
    }

    /// SwiftUI controls don't report focus through accessibility. Starts at an `anchor` where focus can be verified,
    /// presses Tab `count` times, then presses Space.
    private func press(_ app: XCUIApplication, tabs count: Int, after anchor: String, line: UInt = #line) {
        let start = element(app, anchor)
        guard start.waitForExistence(timeout: timeout) else { return XCTFail(anchor, line: line) }
        let focused = app.descendants(matching: .any).matching(identifier: anchor)
            .matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
        for _ in 0..<40 where !focused.exists { app.typeKey(.tab, modifierFlags: []) }
        guard focused.exists else { return XCTFail("Cannot focus \(anchor)", line: line) }
        for _ in 0..<count { app.typeKey(.tab, modifierFlags: []) }
        app.typeKey(.space, modifierFlags: [])
    }

    private func shows(_ app: XCUIApplication, _ text: String, line: UInt = #line) {
        XCTAssertTrue(app.showing(text).waitForExistence(timeout: timeout), text, line: line)
    }

    private func gone(_ app: XCUIApplication, _ id: String, line: UInt = #line) {
        XCTAssertTrue(isSoon { !self.element(app, id).exists }, id, line: line)
    }

    private func selectAppProject(_ app: XCUIApplication) {
        app.chooseProjectInPicker("app")
        gone(app, "session:Tidy the notes")
        wait(app, check)
    }

    private func checkTime(_ app: XCUIApplication, _ time: String, line: UInt = #line) {
        let menu = element(app, "sessions:auto-time")
        XCTAssertTrue(isSoon { menu.exists && menu.title.contains(time) }, time, line: line)
    }

    /// The draft number appears in the menu button's title. Searching its label and value won't find it.
    private func checkDraft(_ app: XCUIApplication, _ name: String, line: UInt = #line) {
        let menu = element(app, "suggestion:drafts")
        XCTAssertTrue(isSoon { menu.exists && menu.title == name }, name, line: line)
    }

    private func review(_ app: XCUIApplication) {
        click(app, check)
        click(app, "sessions:review")
        gone(app, "sessions:review")
    }

    private func accept(_ app: XCUIApplication) {
        click(app, "suggestion:accept")
        gone(app, "suggestion:accept")
        gone(app, "suggestion:message")
        click(app, "improve:results")
        click(app, result)
    }

    private func waitForSuggestionAgain(_ app: XCUIApplication) {
        wait(app, "suggestion:accept")
        click(app, "improve:suggestions")
        wait(app, suggestion)
        wait(app, "suggestion:accept")
        click(app, "improve:results")
        gone(app, result)
    }

    func testSelectionFilterKeyboardAndSchedule() throws {
        let app = try start()
        shows(app, "look for things you keep repeating")
        click(app, check)
        wait(app, "sessions:selected")
        XCTAssertFalse(element(app, "session:title").exists)
        click(app, "sessions:clear")
        gone(app, "sessions:selected")
        click(app, "sessions:filter")
        app.typeText("checkout")
        gone(app, "session:Tidy the notes")
        app.typeKey("a", modifierFlags: .command)
        XCTAssertFalse(element(app, "sessions:selected").exists)
        app.typeKey(.return, modifierFlags: [])
        app.typeKey("a", modifierFlags: .command)
        shows(app, "1 selected")
        app.typeKey(.escape, modifierFlags: [])
        gone(app, "sessions:selected")
        click(app, "sessions:auto")
        wait(app, "sessions:auto-time")
        checkTime(app, "22:00")
        click(app, "sessions:auto-time")
        let time = app.menuItems["08:00"].firstMatch
        if !time.waitForExistence(timeout: 1) {
            let submenu = app.menuItems["Time"].firstMatch
            guard submenu.waitForExistence(timeout: timeout) else { return XCTFail("Missing time menu") }
            submenu.hover()
        }
        guard time.waitForExistence(timeout: timeout) else { return XCTFail("Missing 08:00") }
        time.click()
        checkTime(app, "08:00")
        click(app, check)
        wait(app, "sessions:selected")
        selectAppProject(app)
        shows(app, "Enabled for this Mac")
        checkTime(app, "08:00")
        gone(app, "sessions:selected")
        XCTAssertFalse(element(app, "sessions:auto").isEnabled)
        app.typeKey("[", modifierFlags: .command)
        click(app, "sessions:auto")
        gone(app, "sessions:auto-time")
    }

    func testReviewSwitchReachApplyGloballySeeDiffAndUndoInPlace() throws {
        let app = try start(dark: true)
        XCTAssertTrue(isSoon { app.mainWindow.brightness < 0.5 })
        let original = try ReviewHome.contents(ReviewHome.global, in: app)
        let project = try ReviewHome.contents(ReviewHome.project, in: app)
        review(app)
        wait(app, suggestion)
        shows(app, ReviewHome.change)
        shows(app, "Earlier versions")
        click(app, suggestion)
        gone(app, "suggestion:accept")
        click(app, suggestion)
        let reach = element(app, "suggestion:reach")
        XCTAssertTrue(reach.waitForExistence(timeout: timeout))
        XCTAssertTrue(reach.radioButtons["app"].exists)
        shows(app, "Only affects app")
        reach.radioButtons["All projects"].click()
        shows(app, "~/.claude/CLAUDE.md")
        shows(app, ReviewHome.globalChange)
        shows(app, "Affects all Claude Code projects")
        click(app, "suggestion:quote:0")
        wait(app, "session:title")
        app.typeKey("[", modifierFlags: .command)
        shows(app, "Affects all Claude Code projects")
        click(app, "suggestion:accept")
        shows(app, "Added the coupon rule.")
        shows(app, "+ \(ReviewHome.globalChange)")
        wait(app, suggestion)
        shows(app, "Earlier versions")
        shows(app, "Review a newer session")
        keepScreenshot(app, "result-waiting")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), project)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.global, in: app), original + ReviewHome.globalChange + "\n")
        click(app, "result:undo")
        wait(app, "suggestion:accept")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.global, in: app), original)
    }

    func testTheCommandThatContinuesASessionIsCopied() throws {
        let app = try start()
        click(app, "session:\(ReviewHome.coupon)")
        wait(app, "session:view")
        element(app, "session:view").radioButtons["Session info"].click()
        NSPasteboard.general.clearContents()
        click(app, "session:resume")
        XCTAssertTrue(isSoon { NSPasteboard.general.string(forType: .string)?.contains("/work/app && claude --resume ") == true })
        keepScreenshot(app, "session-resume")
    }

    func testAResultSaysWhetherTheProblemCameBack() throws {
        let app = try start("again")
        review(app)
        accept(app)
        shows(app, "Review a newer session")
        try SessionHome.sayNow(ReviewHome.reminder, for: app)
        click(app, "improve:sessions")
        review(app)
        wait(app, "suggestion:accept")
        click(app, "improve:results")
        shows(app, "Came up again")
        click(app, result)
        shows(app, "This came up again in the 1 session reviewed since.")
        shows(app, ReviewHome.reminder)
        keepScreenshot(app, "result-again")
        click(app, "result:again:suggestion")
        wait(app, "suggestion:accept")
    }

    func testReviewAcceptAndUndoWithOnlyTheKeyboard() throws {
        let app = try startWithKeyboard()
        let original = try ReviewHome.contents(ReviewHome.project, in: app)
        // Tab through the date checkbox to the first session's checkbox.
        press(app, tabs: 2, after: "sessions:filter")
        wait(app, "sessions:selected")
        app.typeKey(.return, modifierFlags: .command)
        wait(app, "suggestion:accept")
        // Tab through the sidebar, title, quote, Edit, Discuss, scope and Reject to reach Accept.
        press(app, tabs: 8, after: "settings:open")
        shows(app, "Added the coupon rule.")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), original + ReviewHome.change + "\n")
        // Tab through the sidebar, title, and one quote to reach Undo.
        press(app, tabs: 4, after: "settings:open")
        wait(app, "suggestion:accept")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), original)
    }

    func testDiscussSendAndReturnFocusWithOnlyTheKeyboard() throws {
        let app = try startWithKeyboard()
        press(app, tabs: 2, after: "sessions:filter")
        wait(app, "sessions:selected")
        app.typeKey(.return, modifierFlags: .command)
        wait(app, "suggestion:discuss")
        gone(app, "suggestion:message")
        try ReviewHome.setMode("empty", in: app)
        press(app, tabs: 5, after: "settings:open")
        wait(app, "suggestion:message")
        app.typeText("Is that necessary?")
        app.typeKey(.return, modifierFlags: [])
        shows(app, "No suitable revision for this scope.")
        app.typeText("Keep it short")
        app.typeKey(.escape, modifierFlags: [])
        gone(app, "suggestion:message")
        // Space reopens the discussion only if Esc returned focus to Discuss.
        app.typeKey(.space, modifierFlags: [])
        wait(app, "suggestion:message")
        XCTAssertEqual(element(app, "suggestion:message").value as? String, "Keep it short")
    }

    func testTabReachesSessionsBelowTheWindow() throws {
        let more = 50
        let app = try startWithKeyboard { try SessionHome.add(more, for: $0) }
        // Tab through the date checkbox and each session's checkbox and title. Stop at the last session's checkbox.
        press(app, tabs: 1 + (more + 1) * 2 + 1, after: "sessions:filter")
        shows(app, "1 selected")
        let last = element(app, "session-check:Question \(more - 1)")
        XCTAssertTrue(last.isHittable && last.value as? Int == 1)
        XCTAssertFalse(element(app, check).exists && element(app, check).isHittable)
        for _ in 0..<(more + 1) * 2 { app.typeKey(.tab, modifierFlags: .shift) }
        app.typeKey(.space, modifierFlags: [])
        shows(app, "2 selected")
        XCTAssertTrue(element(app, check).isHittable && element(app, check).value as? Int == 1)
        app.typeKey(.escape, modifierFlags: [])
        gone(app, "sessions:selected")
    }

    func testTheReviewShortcutWaitsUntilTheProjectPickerCloses() throws {
        let app = try start()
        click(app, check)
        click(app, "scope:choose")
        wait(app, "scope:filter")
        app.typeKey(.return, modifierFlags: .command)
        XCTAssertFalse(isSoon { ReviewHome.starts(in: app) > 0 })
        app.typeKey(.escape, modifierFlags: [])
        gone(app, "scope:filter")
        app.typeKey(.return, modifierFlags: .command)
        wait(app, "suggestion:accept")
        XCTAssertEqual(ReviewHome.starts(in: app), 1)
    }

    func testTheReviewShortcutWorksAfterTheButtonScrollsAway() throws {
        let title = "Go through every page"
        let app = try start { try SessionHome.addLongTalk(title, for: $0) }
        click(app, "session:\(title)")
        wait(app, "session:review")
        let page = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.6))
        for _ in 0..<20 where element(app, "session:review").exists { page.scroll(byDeltaX: 0, deltaY: -600) }
        gone(app, "session:review")
        app.typeKey(.return, modifierFlags: .command)
        wait(app, "suggestion:accept")
    }

    func testAHandledSuggestionStaysUntilThePageIsOpenedAgain() throws {
        let app = try start()
        review(app)
        click(app, "suggestion:reject")
        wait(app, "result:restore")
        wait(app, suggestion)
        click(app, "suggestion:quote:0")
        wait(app, "session:title")
        app.typeKey("[", modifierFlags: .command)
        wait(app, "result:restore")
        click(app, "improve:sessions")
        click(app, "improve:suggestions")
        gone(app, suggestion)
        click(app, "suggestions:results")
        wait(app, result)
    }

    func testSuggestionsOutsideTheScopeCanBeOpenedFromAnotherTool() throws {
        let app = try start()
        selectAppProject(app)
        review(app)
        wait(app, suggestion)
        app.selectTool("Codex")
        gone(app, suggestion)
        click(app, "suggestions:elsewhere:claudeCode")
        wait(app, suggestion)
        gone(app, "suggestions:elsewhere:claudeCode")
        app.typeKey("[", modifierFlags: .command)
        wait(app, "suggestions:elsewhere:claudeCode")
    }

    func testLimitAGlobalSuggestionToOneProjectThenDiscussAcceptAndUndo() throws {
        let app = try start("only-global")
        let before = try ReviewHome.contents(ReviewHome.project, in: app)
        let global = try ReviewHome.contents(ReviewHome.global, in: app)
        review(app)
        shows(app, ReviewHome.globalChange)
        keepScreenshot(app, "suggestion-global")
        try ReviewHome.setMode("drafting", in: app)
        click(app, "suggestion:reach")
        app.menuItems["app (ask Claude Code to draft it)"].firstMatch.click()
        wait(app, "suggestion:progress")
        wait(app, "suggestion:stop")
        shows(app, "Discuss with Claude Code")
        try ReviewHome.setMode("normal", in: app)
        shows(app, "Make this apply only to app")
        shows(app, ReviewHome.firstDraft)
        shows(app, "Only affects app")
        app.typeText("Keep the total unchanged")
        app.typeKey(.return, modifierFlags: [])
        shows(app, ReviewHome.secondDraft)
        shows(app, "Draft 3")
        let words = app.showing("Keep the total unchanged")
        let input = element(app, "suggestion:message")
        // The card is beside the discussion, so the draft appears only there until the column covers the card.
        let drafts = app.descendants(matching: .any).matching(.showing(ReviewHome.secondDraft))
        XCTAssertFalse(drafts.allElementsBoundByIndex.contains { $0.frame.minX >= input.frame.minX })
        let discuss = element(app, "suggestion:discuss")
        XCTAssertTrue(discuss.label == "Discuss (2)" || discuss.title == "Discuss (2)")
        XCTAssertLessThan(app.mainWindow.frame.maxY - input.frame.maxY, 40)
        keepScreenshot(app, "suggestion-discussed")
        // After the reply and new draft appear, typing can continue without clicking the input field again.
        app.typeText("Check the totals")
        XCTAssertTrue(isSoon { input.value as? String == "Check the totals" })
        app.typeKey("a", modifierFlags: .command)
        app.typeKey(.delete, modifierFlags: [])
        click(app, "panel:fill")
        gone(app, "suggestion:accept")
        XCTAssertTrue(
            isSoon {
                drafts.allElementsBoundByIndex.contains { words.frame.maxY <= $0.frame.minY && $0.frame.maxY <= input.frame.minY }
            })
        click(app, "panel:fill")
        wait(app, "suggestion:accept")
        click(app, "suggestion:previous")
        shows(app, ReviewHome.firstDraft)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), before)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.global, in: app), global)
        accept(app)
        wait(app, "result:undo")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), before + ReviewHome.secondDraft + "\n")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.global, in: app), global)
        click(app, "result:undo")
        waitForSuggestionAgain(app)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), before)
    }

    func testTheDiscussionFollowsRepliesUnlessReadingAnEarlierMessage() throws {
        let app = try start("only-project")
        review(app)
        try ReviewHome.setMode("explanation", in: app)
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        app.typeText("Explain the calculation")
        app.typeKey(.return, modifierFlags: [])
        let last = app.showing("The order total stays the same.")
        let first = app.showing("Explain the calculation")
        let field = element(app, "suggestion:message")
        let window = app.mainWindow
        XCTAssertTrue(last.waitForExistence(timeout: timeout))
        XCTAssertTrue(isSoon { window.frame.contains(last.frame) && last.frame.maxY <= field.frame.minY })
        let panel = window.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.5))
        panel.scroll(byDeltaX: 0, deltaY: 4000)
        XCTAssertTrue(isSoon { first.exists && window.frame.contains(first.frame) })
        let top = first.frame.minY
        try ReviewHome.setMode("normal", in: app)
        app.typeText("Revise the draft")
        app.typeKey(.return, modifierFlags: [])
        shows(app, ReviewHome.firstDraft)
        XCTAssertEqual(first.frame.minY, top, accuracy: 1)
        click(app, "panel:close")
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        let latest = app.showing("Updated")
        XCTAssertTrue(isSoon { window.frame.contains(latest.frame) && latest.frame.maxY <= field.frame.minY })
    }

    func testTheDiscussionClosesWhenItsCardClosesOrAnotherOpens() throws {
        let app = try start("pair")
        review(app)
        let other = "suggestion:Document the checkout flow"
        wait(app, other)
        click(app, suggestion)
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        click(app, suggestion)
        gone(app, "suggestion:message")
        gone(app, "suggestion:accept")
        click(app, suggestion)
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        click(app, other)
        gone(app, "suggestion:message")
        shows(app, "Document the steps.")
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        click(app, "suggestion:reject")
        gone(app, "suggestion:message")
        wait(app, "result:restore")
    }

    func testTheDiscussionCoversTheSmallestWindowAndShowsTheCurrentDraft() throws {
        let app = try start("only-project") { try TestEnvironment.setWindow(width: 900, height: 572, for: $0) }
        review(app)
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        gone(app, "suggestion:accept")
        gone(app, "panel:fill")
        app.typeText("Keep the total unchanged")
        app.typeKey(.return, modifierFlags: [])
        shows(app, ReviewHome.secondDraft)
        shows(app, "Draft 2")
        shows(app, "CLAUDE.md")
        let draft = app.showing(ReviewHome.secondDraft)
        let field = element(app, "suggestion:message")
        XCTAssertTrue(isSoon { app.mainWindow.frame.contains(draft.frame) && draft.frame.maxY <= field.frame.minY })
        XCTAssertLessThan(app.mainWindow.frame.maxY - field.frame.maxY, 40)
        keepScreenshot(app, "suggestion-discussed-narrow")
        click(app, "panel:close")
        gone(app, "suggestion:message")
        wait(app, "suggestion:accept")
        shows(app, ReviewHome.secondDraft)
        keepScreenshot(app, "suggestion-card-narrow")
        // The column covers the card, so it has to explain why a message wasn't sent.
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        app.typeText("Check expired coupons")
        let work = try TestEnvironment.home(of: app).appendingPathComponent("work")
        try FileManager.default.moveItem(at: work.appendingPathComponent("app"), to: work.appendingPathComponent("moved"))
        app.typeKey(.return, modifierFlags: [])
        wait(app, "suggestion:error")
        gone(app, "suggestion:accept")
        XCTAssertEqual(field.value as? String, "Check expired coupons")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:error").frame.maxY <= field.frame.minY })
        keepScreenshot(app, "suggestion-unsent-narrow")
    }

    func testAnswersAndStoppingKeepTheDraftAndUnsentWordsStay() throws {
        let app = try start("only-project")
        let before = try ReviewHome.contents(ReviewHome.project, in: app)
        review(app)
        wait(app, "suggestion:discuss")
        gone(app, "suggestion:message")
        let quote = element(app, "suggestion:quote:0")
        let change = app.showing(ReviewHome.change)
        let accept = element(app, "suggestion:accept")
        XCTAssertTrue(isSoon { quote.frame.maxY <= change.frame.minY && change.frame.maxY <= accept.frame.minY })
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        XCTAssertFalse(element(app, "suggestion:send").isEnabled)
        try ReviewHome.setMode("empty", in: app)
        app.typeText("Keep it short")
        click(app, "panel:fill")
        gone(app, "suggestion:accept")
        app.typeKey(.escape, modifierFlags: [])
        gone(app, "suggestion:message")
        wait(app, "suggestion:accept")
        click(app, "improve:sessions")
        click(app, "improve:suggestions")
        click(app, "suggestion:discuss")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:message").value as? String == "Keep it short" })
        click(app, "suggestion:send")
        shows(app, "No suitable revision for this scope. Your previous draft was kept.")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:message").value as? String == "" })
        try ReviewHome.setMode("slow", in: app)
        app.typeText("Why this file?")
        click(app, "suggestion:send")
        wait(app, "suggestion:stop")
        wait(app, "suggestion:progress")
        // Take both positions from the same snapshot to avoid comparing coordinates from different points in the
        // animation.
        let window = try app.mainWindow.snapshot()
        func frame(_ id: String) throws -> CGRect {
            let control = try XCTUnwrap(window.first { $0.identifier == "suggestion:\(id)" })
            XCTAssertFalse(control.frame.isEmpty)
            return control.frame
        }
        let field = try frame("message")
        let stop = try frame("stop")
        XCTAssertTrue(field.minY < stop.maxY && stop.minY < field.maxY)
        XCTAssertLessThanOrEqual(field.maxX, stop.minX)
        XCTAssertLessThanOrEqual(try frame("progress").maxY, min(field.minY, stop.minY))
        XCTAssertLessThanOrEqual(try frame("accept").maxX, field.minX)
        XCTAssertLessThan(window.frame.maxY - field.maxY, 40)
        for id in ["accept", "reject", "edit"] {
            XCTAssertFalse(element(app, "suggestion:\(id)").isEnabled)
        }
        keepScreenshot(app, "suggestion-answering")
        click(app, "panel:close")
        gone(app, "suggestion:message")
        shows(app, "Claude Code is answering")
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        app.typeText("One more question")
        element(app, "suggestion:stop").doubleClick()
        shows(app, "You stopped this. The suggestion didn’t change.")
        wait(app, "suggestion:again")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:send").isEnabled })
        XCTAssertEqual(element(app, "suggestion:message").value as? String, "One more question")
        shows(app, ReviewHome.change)
        XCTAssertTrue(isSoon { self.element(app, "suggestion:accept").isEnabled })
        XCTAssertFalse(element(app, "suggestion:drafts").exists)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), before)
        // Stopping the tool isn't a failure. A reply that doesn't arrive is.
        XCTAssertFalse(element(app, "suggestion:discuss").label.contains("Failed"))
        try ReviewHome.setMode("signed-out", in: app)
        click(app, "suggestion:send")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:discuss").label.contains("Failed") })
    }

    func testEditSwitchAndRestoreDraftsWithoutStartingTheTool() throws {
        let app = try start()
        review(app)
        shows(app, ReviewHome.change)
        let starts = ReviewHome.starts(in: app)
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        app.typeText("A question")
        XCTAssertTrue(isSoon { self.element(app, "suggestion:send").isEnabled })
        click(app, "suggestion:edit")
        XCTAssertFalse(element(app, "suggestion:accept").isEnabled)
        XCTAssertFalse(element(app, "suggestion:send").isEnabled)
        click(app, "panel:close")
        click(app, "suggestion:edit:0")
        app.typeKey("a", modifierFlags: .command)
        app.typeText("Test expired coupons too.")
        keepScreenshot(app, "suggestion-editing")
        click(app, "suggestion:edit:save")
        gone(app, "suggestion:edit:save")
        shows(app, "Test expired coupons too.")
        checkDraft(app, "Draft 2 · Changed by you")
        element(app, "suggestion:reach").radioButtons["All projects"].click()
        shows(app, ReviewHome.globalChange)
        shows(app, "Affects all Claude Code projects")
        click(app, "suggestion:drafts")
        keepScreenshot(app, "suggestion-drafts")
        app.menuItems.matching(NSPredicate(format: "title BEGINSWITH %@", "Draft 1 · From the review")).firstMatch.click()
        shows(app, ReviewHome.change)
        shows(app, "Only affects app")
        checkDraft(app, "Draft 4 · Changed by you")
        XCTAssertEqual(ReviewHome.starts(in: app), starts)
    }

    func testOnlyOneReachAndJumpFromQuoteToTheRightTurnAndBack() throws {
        let app = try start("only-project")
        review(app)
        wait(app, "suggestion:accept")
        XCTAssertFalse(element(app, "suggestion:reach").exists)
        shows(app, "Only affects app")
        click(app, "suggestion:discuss")
        wait(app, "suggestion:message")
        click(app, "suggestion:quote:0")
        wait(app, "session:title")
        wait(app, "step:5")
        XCTAssertFalse(element(app, "step:1").exists)
        app.typeKey("[", modifierFlags: .command)
        wait(app, "suggestion:accept")
        wait(app, "suggestion:message")
        app.typeKey("]", modifierFlags: .command)
        wait(app, "step:5")
        click(app, "improve:sessions")
        gone(app, "session:title")
        click(app, "session:\(ReviewHome.coupon)")
        click(app, "session:related:\(ReviewHome.title)")
        wait(app, "suggestion:accept")
        app.typeKey("[", modifierFlags: .command)
        click(app, "session:back")
        gone(app, "session:title")
        wait(app, check)
    }

    func testEachQuoteOpensItsOwnTurn() throws {
        let app = try start("grouped")
        click(app, "session-check:Tidy the notes")
        review(app)
        let first = element(app, "suggestion:quote:0")
        let last = element(app, "suggestion:quote:1")
        wait(app, "suggestion:quote:2")
        XCTAssertTrue(first.displaysValue("Also cover the empty code"))
        XCTAssertTrue(first.displaysValue(ReviewHome.coupon))
        XCTAssertTrue(last.displaysValue(ReviewHome.coupon))
        XCTAssertLessThan(first.frame.minY, last.frame.minY)
        click(app, "suggestion:quote:1")
        wait(app, "step:1")
        XCTAssertFalse(element(app, "step:5").exists)
        app.typeKey("[", modifierFlags: .command)
        click(app, "suggestion:quote:0")
        wait(app, "step:5")
        XCTAssertFalse(element(app, "step:1").exists)
    }

    func testADayIsSelectedTogetherAndLongEvidenceIsShownInFull() throws {
        let app = try start("many") { try SessionHome.add(2, for: $0) }
        let day = app.checkBoxes.matching(NSPredicate(format: "identifier BEGINSWITH 'sessions:day:'")).firstMatch
        XCTAssertTrue(day.waitForExistence(timeout: timeout))
        day.click()
        shows(app, "4 selected")
        day.click()
        gone(app, "sessions:selected")
        day.click()
        click(app, "sessions:review")
        wait(app, "suggestion:quote:2")
        XCTAssertFalse(element(app, "suggestion:quote:3").exists)
        click(app, "suggestion:quotes:more")
        wait(app, "suggestion:quote:4")
        gone(app, "suggestion:quotes:more")
    }

    func testRelatedSuggestionHighlightsBothLinesAndOpensTheOtherSession() throws {
        let app = try start("grouped")
        click(app, "session-check:Tidy the notes")
        review(app)
        wait(app, "suggestion:accept")
        click(app, "improve:sessions")
        click(app, "session:\(ReviewHome.coupon)")
        let row = element(app, "session:related:\(ReviewHome.title)")
        let other = element(app, "session:other:Tidy the notes")
        wait(app, "turn:0")
        wait(app, "session:other:Tidy the notes")
        element(app, "session:title").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).hover()
        let normal = (row.brightness, other.brightness)
        row.hover()
        XCTAssertTrue(isSoon { abs(other.brightness - normal.1) > 0.01 })
        other.hover()
        XCTAssertTrue(isSoon { abs(row.brightness - normal.0) > 0.01 })
        other.click()
        XCTAssertTrue(isSoon { self.element(app, "session:title").displaysValue("Tidy the notes") })
        click(app, "session:related:\(ReviewHome.title)")
        wait(app, "suggestion:accept")
    }

    func testReviewFromSessionSearchNavigateStepsAndReadTheInfoCards() throws {
        let app = try start()
        click(app, "session:\(ReviewHome.coupon)")
        click(app, "session:search")
        app.typeText("pnpm")
        wait(app, "step:2")
        XCTAssertFalse(app.showing("Also cover the empty code").exists)
        XCTAssertFalse(element(app, "step:1").exists)
        click(app, "turn:0:all")
        wait(app, "step:1")
        click(app, "step:2")
        shows(app, "FAIL checkout")
        app.typeKey(.upArrow, modifierFlags: [])
        shows(app, "+ const coupon = 3")
        app.typeKey(.downArrow, modifierFlags: [])
        shows(app, "FAIL checkout")
        click(app, "panel:close")
        click(app, "session:filter")
        app.menuItems["Failures"].firstMatch.click()
        gone(app, "step:1")
        element(app, "session:view").radioButtons["Session info"].click()
        wait(app, "session:figures")
        for name in ["Activity", "Token usage", "Configuration used", "Subagents", "Execution", "Location", "Record"] {
            wait(app, "session:info:\(name)")
        }
        click(app, "session:review")
        wait(app, suggestion)
        click(app, "improve:sessions")
        let row = element(app, "session:\(ReviewHome.coupon)")
        XCTAssertTrue(isSoon { row.exists && row.displaysValue("1 suggestion") })
        click(app, "improve:suggestions")
        click(app, "suggestion:reject")
        wait(app, "result:restore")
        click(app, "improve:sessions")
        XCTAssertTrue(isSoon { row.exists && row.displaysValue("Reviewed") })
    }

    func testRejectFilterAndRestore() throws {
        let app = try start()
        click(app, "improve:results")
        shows(app, "No results yet")
        click(app, "improve:sessions")
        review(app)
        wait(app, suggestion)
        element(app, "suggestion:reach").radioButtons["All projects"].click()
        shows(app, ReviewHome.globalChange)
        click(app, "suggestion:reject")
        wait(app, "result:restore")
        click(app, "improve:results")
        wait(app, result)
        let filter = element(app, "results:filter")
        filter.radioButtons["Changed 0"].click()
        gone(app, result)
        filter.radioButtons["Couldn’t change 0"].click()
        gone(app, result)
        filter.radioButtons["All 1"].click()
        wait(app, result)
        filter.radioButtons["Rejected 1"].click()
        wait(app, result)
        click(app, result)
        // The result has the scope that was on the card.
        for text in ["Missing from the project instructions.", "~/.claude/CLAUDE.md", ReviewHome.globalChange] { shows(app, text) }
        XCTAssertFalse(app.showing(ReviewHome.change).exists)
        click(app, "result:restore")
        waitForSuggestionAgain(app)
    }

    func testProgressStaysWithTheToolAndCanBeCancelled() throws {
        let app = try start("slow")
        review(app)
        wait(app, "review:progress")
        app.selectTool("Codex")
        gone(app, "review:progress")
        wait(app, "suggestions:sessions")
        app.selectTool("Claude Code")
        wait(app, "review:progress")
        click(app, "improve:sessions")
        click(app, check)
        shows(app, "Wait for Claude Code to finish reviewing or making changes.")
        XCTAssertFalse(element(app, "sessions:review").isEnabled)
        click(app, "improve:suggestions")
        click(app, "review:cancel")
        gone(app, "review:progress")
        wait(app, "suggestions:sessions")
        XCTAssertFalse(element(app, "review:retry").exists)
        click(app, "suggestions:sessions")
        wait(app, "sessions:review")
        XCTAssertTrue(isSoon { self.element(app, "sessions:review").isEnabled })
    }

    func testLeavingTheProjectAndModuleKeepsTheReviewInItsOriginalScope() throws {
        let app = try start("slow")
        selectAppProject(app)
        review(app)
        wait(app, "review:progress")
        click(app, "kind:summary")
        wait(app, "project-title:app")
        gone(app, "review:progress")
        click(app, "improve:suggestions")
        wait(app, "review:progress")
        app.typeKey("[", modifierFlags: .command)
        wait(app, check)
        app.typeKey("[", modifierFlags: .command)
        wait(app, "session:Tidy the notes")
        click(app, "improve:suggestions")
        gone(app, "review:progress")
        wait(app, "suggestions:sessions")
        app.chooseProjectInPicker("app")
        wait(app, "review:progress")
        click(app, "review:cancel")
        gone(app, "review:progress")
    }

    func testSignInFailureRetryAndDismiss() throws {
        let app = try start("signed-out", language: "zh-Hans")
        review(app)
        shows(app, "Claude Code 还没有登录。在终端运行 claude auth login 登录以后再试。")
        try ReviewHome.setMode("empty", in: app)
        click(app, "review:retry")
        shows(app, "这 1 段会话里没有发现需要改的地方")
        click(app, "review:dismiss")
        gone(app, "review:dismiss")
        click(app, "suggestions:sessions")
        wait(app, check)
    }

    func testCancellingAChangeWithNoFilesAllowsReturningTheSuggestion() throws {
        let app = try start("slow-change")
        review(app)
        accept(app)
        click(app, "result:cancel")
        shows(app, "You stopped this change.")
        wait(app, "result:restore")
        XCTAssertFalse(element(app, "result:undo").exists)
        click(app, "result:restore")
        waitForSuggestionAgain(app)
    }

    func testFailureCanRetryAndPartialFailureMustUndo() throws {
        let app = try start("failed")
        let original = try ReviewHome.contents(ReviewHome.project, in: app)
        review(app)
        accept(app)
        wait(app, "result:restore")
        XCTAssertFalse(element(app, "result:undo").exists)
        try ReviewHome.setMode("partial", in: app)
        click(app, "result:retry")
        wait(app, "result:undo")
        wait(app, "result:retry")
        XCTAssertFalse(element(app, "result:restore").exists)
        shows(app, "+ \(ReviewHome.change)")
        shows(app, "These files were changed before it stopped.")
        click(app, "result:undo")
        waitForSuggestionAgain(app)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), original)
    }

    func testUndoConflictCanBeCancelledOrRestored() throws {
        let other = "work/app/CLAUDE.local.md"
        let warning = "选择“只撤销其他文件”后，就不能再用这次备份恢复冲突文件。"
        let app = try start("two-files", language: "zh-Hans") { app in
            try TestEnvironment.write("Local rules.\n", to: other, for: app)
        }
        let original = try ReviewHome.contents(ReviewHome.project, in: app)
        review(app)
        accept(app)
        wait(app, "result:undo")
        let later = original + "Use the newer rule instead.\n"
        try TestEnvironment.write(later, to: ReviewHome.project, for: app)
        click(app, "result:undo")
        shows(app, "+ Use the newer rule instead.")
        wait(app, "result:conflict:keep")
        shows(app, warning)
        // The buttons must stay in the window when the diff appears above them.
        XCTAssertTrue(isSoon { app.mainWindow.frame.contains(self.element(app, "result:conflict:keep").frame) })
        click(app, "result:conflict:cancel")
        wait(app, "result:undo")
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), later)

        // The other file is already back to its original state. The remaining file in conflict can't be skipped on its
        // own.
        try TestEnvironment.write("Local rules.\n", to: other, for: app)
        click(app, "result:undo")
        wait(app, "result:conflict:restore")
        XCTAssertFalse(element(app, "result:conflict:keep").exists)
        XCTAssertFalse(app.showing(warning).exists)
        click(app, "result:conflict:restore")
        waitForSuggestionAgain(app)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), original)
    }

    /// Another file changes before confirmation, making the diff longer. The buttons must scroll back into view, but
    /// the page shouldn't pull them back again if the user scrolls away.
    func testAnotherConflictBringsTheButtonsBackIntoView() throws {
        let other = "work/app/CLAUDE.local.md"
        let app = try start("two-files") { app in
            try TestEnvironment.write("Local rules.\n", to: other, for: app)
        }
        review(app)
        accept(app)
        wait(app, "result:undo")
        let edited = try ReviewHome.contents(ReviewHome.project, in: app) + "Use the newer rule instead.\n"
        try TestEnvironment.write(edited, to: ReviewHome.project, for: app)
        click(app, "result:undo")
        wait(app, "result:conflict:keep")
        let restore = element(app, "result:conflict:restore")
        let isInWindow = { restore.exists && app.mainWindow.frame.contains(restore.frame) }
        let warning = app.showing("Later edits are lost")
        XCTAssertTrue(isSoon(isInWindow))
        XCTAssertTrue(app.mainWindow.frame.contains(warning.frame))

        let lines = (1...40).map { "Local edit \($0).\n" }.joined()
        try TestEnvironment.write("Local rules.\n" + lines, to: other, for: app)
        click(app, "result:conflict:restore")
        shows(app, "+ Local edit 1.")
        // Both files have conflicts, leaving no other files to undo separately.
        gone(app, "result:conflict:keep")
        XCTAssertFalse(app.showing("If you undo only the other files").exists)
        XCTAssertTrue(isSoon(isInWindow))
        XCTAssertTrue(app.mainWindow.frame.contains(warning.frame))
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), edited)

        let page = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.5))
        for _ in 0..<20 where isInWindow() { page.scroll(byDeltaX: 0, deltaY: 600) }
        XCTAssertFalse(isInWindow())
        // Changing a configuration file triggers one window refresh.
        try TestEnvironment.write("Another rule.\n", to: ReviewHome.global, for: app)
        XCTAssertFalse(isSoon(isInWindow))
    }
}

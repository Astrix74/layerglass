// Opens search with ⌘K and navigates to items by name and lines by content. Covers credential masking, keyboard focus,
// and keeping the detail view open after search closes.

import AppKit
import XCTest

final class SearchTests: XCTestCase {
    /// The time limit for the initial read and for query results to appear.
    let patience: TimeInterval = 20

    /// Finds an element by its stable accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Finds the first button whose label contains the target text. Each search result appears as a single button.
    @MainActor
    private func row(_ app: XCUIApplication, containing text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    /// Returns the first control in the window displaying the target text.
    @MainActor
    private func text(_ app: XCUIApplication, containing text: String) -> XCUIElement {
        app.showing(text)
    }

    /// Launches the temporary app, opens search with ⌘K, and returns the input field.
    @MainActor
    private func openSearch(_ app: XCUIApplication) -> XCUIElement {
        app.launch()
        XCTAssertTrue(element(app, "search:open").waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        return field
    }

    /// At minimum window height, long result lists scroll and both the last row and keyboard hints fit inside the
    /// window.
    @MainActor
    func testLongResultsFitAShortWindowAndScrollToTheKeyboardSelection() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.setWindow(width: 900, height: 572, for: app)
        for number in 1...18 {
            let name = "portcheck-\(number)"
            try TestEnvironment.write(
                "---\nname: \(name)\ndescription: Local fixture\n---\n# Example",
                to: ".claude/skills/\(name)/SKILL.md", for: app)
        }
        let field = openSearch(app)
        field.typeText("portcheck")
        XCTAssertTrue(row(app, containing: "portcheck").waitForExistence(timeout: patience))
        let footer = app.staticTexts["Esc Close"].firstMatch
        XCTAssertTrue(footer.waitForExistence(timeout: patience))
        // The search overlay hides the sidebar from VoiceOver. Locate the window that hosts search directly.
        let bounds = app.windows.firstMatch.frame
        // The window height includes the toolbar. Excluding it leaves 520 points for content.
        XCTAssertLessThanOrEqual(bounds.height - app.toolbars.firstMatch.frame.height, 521)
        field.typeKey(.upArrow, modifierFlags: [])
        let selected = app.buttons.matching(NSPredicate(format: "selected == true AND label CONTAINS %@", "portcheck")).firstMatch
        XCTAssertTrue(
            isSoon {
                selected.exists && selected.isHittable && bounds.contains(selected.frame)
                    && selected.frame.maxY <= footer.frame.minY
            })
        XCTAssertTrue(bounds.contains(footer.frame))
        keepScreenshot(app, "short-window-search")
    }

    @MainActor
    func testRapidReopeningStartsWithFreshInputAndResults() throws {
        let app = try TestEnvironment.app(for: self)
        let field = openSearch(app)
        for _ in 0..<5 {
            app.typeText("deplo")
            XCTAssertTrue(isSoon { field.exists && field.value as? String == "deplo" })
            XCTAssertTrue(isSoon { self.row(app, containing: "deploy").exists })
            app.typeKey(.escape, modifierFlags: [])
            // Don't wait for the animation to finish. Even a repeat of the last query must start with an empty field.
            app.typeKey("k", modifierFlags: .command)
            XCTAssertTrue(isSoon { field.exists && field.value as? String == "" })
        }
        XCTAssertFalse(row(app, containing: "deploy").exists)
        // The new search session's undo stack mustn't restore the previous query.
        app.typeKey("z", modifierFlags: .command)
        XCTAssertEqual(field.value as? String, "")
        XCTAssertFalse(row(app, containing: "deploy").exists)
        // Accessibility hit testing must follow the current content. Checking only for an element in the tree won't
        // catch a hidden layer blocking clicks.
        XCTAssertTrue(field.isHittable)
        field.typeText("deplo")
        let result = row(app, containing: "deploy")
        XCTAssertTrue(isSoon { result.exists && result.isHittable })
        app.typeKey(.escape, modifierFlags: [])
        let skills = element(app, "kind:skills")
        XCTAssertTrue(isSoon { !field.exists && skills.exists && skills.isHittable })
        skills.click()
    }

    /// The first item is a skill and the last belongs to the body text group. After arrow keys wrap across groups,
    /// Return should open the current VoiceOver selection.
    @MainActor
    func testArrowKeysWrapAcrossGroupsAndEnterOpensTheSelectedName() throws {
        let app = try TestEnvironment.app(for: self)
        let field = openSearch(app)
        field.typeText("deplo")
        XCTAssertTrue(app.staticTexts["Text in files"].waitForExistence(timeout: patience))
        let first = row(app, containing: "deploy")
        XCTAssertTrue(isSoon { first.exists && first.isSelected })
        field.typeKey(.upArrow, modifierFlags: [])
        XCTAssertTrue(isSoon { first.exists && !first.isSelected })
        field.typeKey(.downArrow, modifierFlags: [])
        XCTAssertTrue(isSoon { first.exists && first.isSelected })
        field.typeKey(.return, modifierFlags: [])
        XCTAssertTrue(app.staticTexts["/deploy"].waitForExistence(timeout: patience))
        XCTAssertFalse(field.exists)
    }

    @MainActor
    func testSearchStartsInThisToolAndOnlyExpandsWhenRequested() throws {
        continueAfterFailure = false
        let app = try TestEnvironment.app(for: self)
        let field = openSearch(app)
        field.typeText("diffs small")
        XCTAssertTrue(text(app, containing: "No matches").waitForExistence(timeout: patience))
        let all = element(app, "search:all")
        all.click()
        let hit = row(app, containing: "Keep diffs small.")
        XCTAssertTrue(hit.waitForExistence(timeout: patience))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(field.waitForNonExistence(timeout: patience))
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        field.typeText("diffs small")
        XCTAssertTrue(text(app, containing: "No matches").waitForExistence(timeout: patience))
        XCTAssertFalse(hit.exists)
    }

    @MainActor
    func testANameFindsItsItemAndEnterOpensIt() throws {
        let app = try TestEnvironment.app(for: self)
        // The target is at the end of 750 searchable items. Navigation must bring a row that hasn't been laid out yet
        // into view.
        for number in 1...750 {
            let name = String(format: "a-filler-%03d", number)
            try TestEnvironment.write(
                "---\nname: \(name)\ndescription: A filler skill.\n---\n\n# \(name)\n",
                to: ".claude/skills/\(name)/SKILL.md", for: app)
        }
        let field = openSearch(app)
        // Search input must work even on first launch with no history.
        XCTAssertTrue(field.isHittable)
        field.typeText("deplo")
        XCTAssertTrue(row(app, containing: "deploy").waitForExistence(timeout: patience))
        keepScreenshot(app, "search-name")
        field.typeText("\r")
        // Selecting a skill closes search, scrolls the list to Skills, and opens the matching item in the detail view.
        XCTAssertTrue(app.staticTexts["/deploy"].waitForExistence(timeout: patience))
        XCTAssertFalse(field.exists)
        let target = element(app, "row:deploy")
        XCTAssertTrue(
            isSoon { target.exists && target.isHittable && app.mainWindow.frame.contains(target.frame) },
            "the last matching row is on screen")
        keepScreenshot(app, "search-opened")
    }

    @MainActor
    func testTextInAFileFindsItsLineAndOpensTheWholeFile() throws {
        let app = try TestEnvironment.app(for: self)
        let field = openSearch(app)
        field.typeText("tests first")
        XCTAssertTrue(app.staticTexts["Text in files"].waitForExistence(timeout: patience))
        let line = row(app, containing: "Small commits, tests first")
        XCTAssertTrue(line.exists)
        keepScreenshot(app, "search-text")
        line.click()
        XCTAssertTrue(text(app, containing: "Working agreement").waitForExistence(timeout: patience))
        XCTAssertTrue(text(app, containing: "Configuration sources are grouped by folder").waitForExistence(timeout: patience))
        keepScreenshot(app, "search-text-opened")
    }

    @MainActor
    func testALineFarDownAFileOpensScrolledToIt() throws {
        let app = try TestEnvironment.app(for: self)
        // Generate a rules file longer than 250 lines so the target line falls beyond the first screenful.
        let lines = (1...300).map { $0 == 250 ? "far-away-marker on line 250" : "Line \($0) of a long rule." }
        try TestEnvironment.write(lines.joined(separator: "\n") + "\n", to: ".claude/rules/long.md", for: app)
        let field = openSearch(app)
        field.typeText("far-away-marker")
        let line = row(app, containing: "far-away-marker on line 250")
        XCTAssertTrue(line.waitForExistence(timeout: patience))
        line.click()
        XCTAssertTrue(text(app, containing: "far-away-marker on line 250").waitForExistence(timeout: patience))
        // The marked line comes into view on open, confirming that the result leads to line 250.
        let marked = element(app, "file:marked")
        XCTAssertTrue(marked.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { app.mainWindow.frame.contains(marked.frame) }, "line 250 is on screen")
        keepScreenshot(app, "search-far-line")
    }

    @MainActor
    func testEscClosesTheSearchBoxAndLeavesThePanelOpen() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(element(app, "row:CLAUDE.md").waitForExistence(timeout: patience))
        element(app, "row:CLAUDE.md").click()
        XCTAssertTrue(text(app, containing: "The home folder Layerglass's UI tests read").waitForExistence(timeout: patience))
        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        // Tab should leave focus in the search field so subsequent characters still go into the query.
        field.typeKey(.tab, modifierFlags: [])
        field.typeText("deplo")
        XCTAssertTrue(row(app, containing: "deploy").waitForExistence(timeout: patience))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !field.exists }, "Esc closes the focused search box")
        XCTAssertTrue(text(app, containing: "The home folder Layerglass's UI tests read").exists, "the panel stays open")
    }

    @MainActor
    func testALineWithASecretShowsItMaskedAndTheValueFindsNothing() throws {
        let app = try TestEnvironment.app(for: self)
        let field = openSearch(app)
        field.typeText("GITHUB_TOKEN")
        XCTAssertTrue(app.staticTexts["Text in files"].waitForExistence(timeout: patience))
        XCTAssertTrue(row(app, containing: "\"GITHUB_TOKEN\"").exists)
        try app.requireMask("not-a-real-token")
        keepScreenshot(app, "search-masked")
        // Select the entire query and replace it with the synthetic credential value.
        field.click()
        app.typeKey("a", modifierFlags: .command)
        let query = "not-a-real-token-synthetic"
        // Calling `typeText` directly would put the synthetic value in the action log. Use the system Paste command
        // only in an isolated test clone.
        guard let target = NSWorkspace.shared.frontmostApplication,
            target.bundleIdentifier == "io.github.astrix74.layerglass", app.state == .runningForeground
        else {
            return XCTFail("The test app must own the search field")
        }
        if ProcessInfo.processInfo.environment["LAYERGLASS_ISOLATED_PASTE"] == "1" {
            // Tart disables clipboard sharing between host and guest. Also restrict this write to the current machine
            // and clear it immediately after input if the clipboard is unchanged.
            let board = NSPasteboard.general
            board.prepareForNewContents(with: .currentHostOnly)
            guard board.setString(query, forType: .string) else { return XCTFail("Unable to paste test input") }
            let written = board.changeCount
            defer { if board.changeCount == written { board.clearContents() } }
            app.typeKey("v", modifierFlags: .command)
            XCTAssertTrue(isSoon { (try? field.snapshot().value as? String) == query })
        } else {
            // For an explicit local run, send keystrokes only to the foreground test window without reading or writing
            // the host clipboard. https://developer.apple.com/documentation/coregraphics/cgevent/posttopid(_:)
            let units = Array(query.utf16)
            for down in [true, false] {
                let key = try XCTUnwrap(CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down))
                if down { key.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units) }
                key.postToPid(target.processIdentifier)
            }
            XCTAssertTrue(isSoon { (try? field.snapshot().value as? String) == query })
        }
        XCTAssertTrue(text(app, containing: "No matches").waitForExistence(timeout: patience))
        // The field keeps the original input for editing. Results, the empty state, and accessibility labels must never
        // repeat it.
        let result = try app.snapshot()
        XCTAssertTrue(
            result.first {
                ($0.elementType == .button || $0.elementType == .staticText) && $0.includes(query)
            } == nil)
        // Escape closes the search field.
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !field.exists }, "Esc closes the focused search box")
    }
}

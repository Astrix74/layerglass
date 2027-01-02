// Checks filling the window with the detail column, restoring it, and dragging it wider. The sidebar and main page keep
// their positions, and the detail view preserves its scroll position and manually revealed values.

import XCTest

final class PanelFillTests: XCTestCase {
    /// The time limit for the initial read and for a file to open.
    let patience: TimeInterval = 20

    /// Locates a window element by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Waits for the fill or restore animation to finish and allows a one-point difference from the target position.
    @MainActor
    private func settles(_ element: XCUIElement, at place: CGRect) -> Bool {
        isSoon {
            let now = element.frame
            return abs(now.minX - place.minX) <= 1 && abs(now.minY - place.minY) <= 1
                && abs(now.width - place.width) <= 1 && abs(now.height - place.height) <= 1
        }
    }

    @MainActor
    func testFillingThePanelLeavesTheSidebarTheToolbarAndThePageWhereTheyWere() throws {
        let app = try BusyHome.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        // Select a skill near the bottom so the main page has already scrolled before the detail view opens.
        let row = element(app, "row:skill-30")
        XCTAssertTrue(element(app, "row:skill-01").waitForExistence(timeout: patience), "the skills")
        // Scroll in the middle of the page. XCTest may consider a partly visible row at the edge clickable, so wait for
        // the whole row to enter the window before clicking.
        let page = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6))
        func rowIsReady() -> Bool {
            guard row.exists else { return false }
            let frame = row.frame
            let visible = app.mainWindow.frame.insetBy(dx: 0, dy: 2 * frame.height)
            return !frame.isEmpty && visible.contains(frame) && row.isHittable
        }
        for _ in 0..<40 {
            if rowIsReady() { break }
            page.scroll(byDeltaX: 0, deltaY: -160)
        }
        _ = try XCTUnwrap(rowIsReady() ? row : nil, "the whole skill row is visible and can be clicked")
        row.click()
        XCTAssertTrue(element(app, "tree:SKILL.md").waitForExistence(timeout: patience), "the skill in the panel")
        // Scroll the sidebar away from the top to detect whether filling the window mistakenly rebuilds it.
        app.outlines.firstMatch.scroll(byDeltaX: 0, deltaY: -90)

        let sidebar = element(app, "kind:hooks")
        let tab = element(app, "scope:choose")
        let search = element(app, "search:open")
        let close = app.buttons.matching(NSPredicate(format: "label == %@", "Close (Esc)"))
        let before = (sidebar: sidebar.frame, tab: tab.frame, search: search.frame, row: row.frame)
        XCTAssertEqual(close.count, 1, "one panel")
        keepScreenshot(app, "fill-before")

        app.buttons["Fill the window"].firstMatch.click()
        XCTAssertTrue(app.buttons["Restore"].firstMatch.waitForExistence(timeout: patience), "the panel fills")
        // At full width, the detail column extends from the sidebar's right edge to the window's right edge.
        XCTAssertTrue(
            isSoon { self.element(app, "tree:SKILL.md").frame.minX < before.row.maxX }, "the panel covers the page")
        XCTAssertTrue(settles(sidebar, at: before.sidebar), "the sidebar stays while the panel fills")
        XCTAssertTrue(settles(tab, at: before.tab), "the row of tabs stays while the panel fills")
        XCTAssertTrue(settles(search, at: before.search), "the search button stays while the panel fills")
        XCTAssertEqual(close.count, 1, "still one panel")
        keepScreenshot(app, "fill-filled")

        app.buttons["Restore"].firstMatch.click()
        XCTAssertTrue(app.buttons["Fill the window"].firstMatch.waitForExistence(timeout: patience), "the panel goes back")
        XCTAssertTrue(settles(sidebar, at: before.sidebar), "the sidebar is where it was")
        XCTAssertTrue(settles(tab, at: before.tab), "the row of tabs is where it was")
        XCTAssertTrue(settles(search, at: before.search), "the search button is where it was")
        // The page under the detail column should keep its original scroll position.
        XCTAssertTrue(settles(row, at: before.row), "the page is scrolled to where it was")
        XCTAssertEqual(close.count, 1, "one panel again")
        keepScreenshot(app, "fill-restored")
        // Reusing native buttons must never leave a closed detail view accessible through VoiceOver, shortcuts, or
        // clicks.
        close.firstMatch.click()
        XCTAssertTrue(close.firstMatch.waitForNonExistence(timeout: patience))
        XCTAssertFalse(app.buttons["Fill the window"].exists)
        XCTAssertFalse(app.buttons["Restore"].exists)
        XCTAssertFalse(element(app, "tree:SKILL.md").exists)
        row.click()
        XCTAssertTrue(element(app, "tree:SKILL.md").waitForExistence(timeout: patience))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(close.firstMatch.waitForNonExistence(timeout: patience))
    }

    @MainActor
    func testWhatWasScrolledToAndRevealedInThePanelIsStillThereFilledAndBack() throws {
        let app = try TestEnvironment.app(for: self)
        // Create enough variables to put the final test token beyond the first screenful of the detail view.
        let filler = (1...60).map { "    \"FILLER_\($0)\": \"x\"," }.joined(separator: "\n")
        try TestEnvironment.write(
            """
            {
              "env": {
            \(filler)
                "GITHUB_TOKEN": "not-a-real-token-synthetic"
              }
            }

            """, to: ".claude/settings.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        element(app, "row:env").click()
        let show = app.buttons["Show the value"].firstMatch
        XCTAssertTrue(show.waitForExistence(timeout: patience), "the masked token")
        // Scroll to the token's row and explicitly reveal it.
        let panel = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.6))
        for _ in 0..<40 where !show.isHittable {
            panel.scroll(byDeltaX: 0, deltaY: -200)
        }
        // The system may report the button as clickable when only its top is visible. Scroll down farther to bring the
        // entire button into view.
        panel.scroll(byDeltaX: 0, deltaY: -400)
        show.click()
        let window = app.mainWindow
        // Check the plaintext and its position in the same frame. Keep the plaintext out of XCTest queries, assertion
        // descriptions, and screenshots.
        func visibleInPanel() -> Bool {
            guard let tree = try? window.snapshot(),
                let token = tree.first(matching: { $0.elementType == .staticText && $0.includes("not-a-real-token-synthetic") })
            else { return false }
            return !token.frame.isEmpty && tree.frame.contains(token.frame)
        }
        XCTAssertTrue(isSoon { visibleInPanel() }, "the token shows")

        app.buttons["Fill the window"].firstMatch.click()
        XCTAssertTrue(app.buttons["Restore"].firstMatch.waitForExistence(timeout: patience), "the panel fills")
        XCTAssertTrue(isSoon { visibleInPanel() }, "filled, the token is still shown")

        app.buttons["Restore"].firstMatch.click()
        XCTAssertTrue(app.buttons["Fill the window"].firstMatch.waitForExistence(timeout: patience), "the panel goes back")
        XCTAssertTrue(isSoon { visibleInPanel() }, "back, the token is still shown")
        app.buttons["Hide the value"].firstMatch.click()
        XCTAssertTrue(show.waitForExistence(timeout: patience))
        try window.requireMask("not-a-real-token-synthetic")
        keepScreenshot(app, "fill-restored-masked")
    }

    @MainActor
    func testALineAFileWasOpenedAtIsStillOnScreenFilledAndBack() throws {
        let app = try TestEnvironment.app(for: self)
        // Create long lines that wrap differently at side-by-side and full widths so a key deep in the file changes
        // vertical position as the layout changes.
        let filler = (1...120).map {
            "    \"FILLER_\($0)\": \"a value long enough that the panel beside the page folds this line more than once, number \($0)\","
        }.joined(separator: "\n")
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
        let written = app.links.matching(NSPredicate(format: "label BEGINSWITH %@", "settings.json, line")).firstMatch
        XCTAssertTrue(written.waitForExistence(timeout: patience))
        written.click()
        let marked = element(app, "file:marked")
        let window = app.mainWindow
        XCTAssertTrue(marked.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { window.frame.contains(marked.frame) }, "the key's line is on screen")
        let beside = marked.frame

        app.buttons["Fill the window"].firstMatch.click()
        XCTAssertTrue(app.buttons["Restore"].firstMatch.waitForExistence(timeout: patience), "the panel fills")
        // Check that the line gets wider when the detail column fills the window to verify that the text actually
        // rewraps at the new width.
        XCTAssertTrue(isSoon { marked.frame.width > beside.width + 100 }, "the text is folded for the filled panel")
        XCTAssertTrue(isSoon { window.frame.contains(marked.frame) }, "filled, the key's line is on screen")
        keepScreenshot(app, "fill-marked-filled")

        // The first Escape restores the full-width detail column to the side-by-side layout.
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(app.buttons["Fill the window"].firstMatch.waitForExistence(timeout: patience), "Esc puts the panel back")
        XCTAssertTrue(isSoon { abs(marked.frame.width - beside.width) <= 1 }, "the text is folded for the panel beside the page")
        XCTAssertTrue(isSoon { window.frame.contains(marked.frame) }, "back, the key's line is on screen")
        keepScreenshot(app, "fill-marked-restored")
        // The second Escape closes the detail column.
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !marked.exists }, "a second Esc closes the panel")
    }

    @MainActor
    func testRestoringThePanelMeasuresTheWholeWrappedTextAgain() throws {
        let app = try TestEnvironment.app(for: self)
        let paragraph = String(repeating: "A paragraph that wraps across several lines in the narrow detail panel. ", count: 5)
        let body = (1...12).map { "\($0). \(paragraph)" }.joined(separator: "\n\n")
        try TestEnvironment.write(
            "---\nname: reflow\ndescription: Test wrapping.\n---\n\n\(body)\n",
            to: ".claude/skills/reflow/SKILL.md", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        element(app, "row:reflow").click()
        let text = app.textViews.firstMatch
        XCTAssertTrue(text.waitForExistence(timeout: patience))
        let beside = text.frame

        app.buttons["Fill the window"].firstMatch.click()
        XCTAssertTrue(app.buttons["Restore"].firstMatch.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { text.frame.width > beside.width + 100 && text.frame.height < beside.height })
        let filled = text.frame

        app.buttons["Restore"].firstMatch.click()
        XCTAssertTrue(app.buttons["Fill the window"].firstMatch.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { abs(text.frame.width - beside.width) <= 1 })
        XCTAssertTrue(
            isSoon { abs(text.frame.height - beside.height) <= 1 },
            "after the text wraps again in the narrow column, it should return to its original height and fit inside the card (filled \(filled), original \(beside), restored \(text.frame))"
        )
        keepScreenshot(app, "fill-wrapped-restored")
    }

    @MainActor
    func testDraggingThePanelsLeftEdgeMakesItWiderAndTheToolbarStays() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        element(app, "row:deploy").click()
        let tree = element(app, "tree:SKILL.md")
        XCTAssertTrue(tree.waitForExistence(timeout: patience), "the skill in the panel")
        let tab = element(app, "scope:choose")
        let beforeTab = tab.frame
        let handle = element(app, "panel:edge")
        XCTAssertTrue(handle.exists, "the panel's edge is there for accessibility")
        let sidebar = app.outlines.firstMatch.frame.maxX
        let right = app.mainWindow.frame.maxX
        // The page keeps at least 420 points and the detail column stays between 340 and 900 points wide. In a narrow
        // window, the column may already be at its maximum width when it opens.
        let widestEdge = max(sidebar + 420, right - 900)
        let narrowestEdge = right - 340
        let start = handle.frame.midX
        let shrink = min(100, floor(narrowestEdge - start))
        XCTAssertGreaterThanOrEqual(shrink, 10, "the window should allow the detail panel to resize")
        let inside = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5))
        inside.click(forDuration: 0.2, thenDragTo: inside.withOffset(CGVector(dx: shrink, dy: 0)))
        XCTAssertTrue(
            isSoon { abs(handle.frame.midX - start - shrink) <= 2 },
            "dragging from the right side of the divider should narrow the detail panel enough to leave room to drag left")
        let before = handle.frame.midX
        let distance = min(100, floor(before - widestEdge))
        XCTAssertGreaterThanOrEqual(distance, 10)
        // The hit area includes the spot four points to the left of the line, so users can grab the divider from either
        // side.
        let edge = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.5))
        // Use `click(forDuration:thenDragTo:)` for a mouse drag on macOS. A touchscreen long press can't move this
        // divider.
        edge.click(forDuration: 0.2, thenDragTo: edge.withOffset(CGVector(dx: -distance, dy: 0)))
        XCTAssertTrue(
            isSoon { abs(handle.frame.midX - (before - distance)) <= 2 },
            "the divider should move \(distance) points with the drag but moved from \(before) to \(handle.frame.midX)")
        XCTAssertTrue(settles(tab, at: beforeTab), "the row of tabs stays while the panel is dragged wider")
        // Click the divider to give it keyboard focus. Right Arrow narrows the column by one step and Left Arrow
        // restores it. System focus and VoiceOver use the same edge.
        let afterDrag = handle.frame.midX
        handle.click()
        XCTAssertEqual(handle.frame.midX, afterDrag, accuracy: 2, "clicking the divider should preserve the current width")
        keepScreenshot(app, "panel-divider-focused")
        app.typeKey(.rightArrow, modifierFlags: [])
        let afterRight = min(afterDrag + 40, narrowestEdge)
        XCTAssertTrue(isSoon { abs(handle.frame.midX - afterRight) <= 2 }, "the right arrow key should narrow the detail panel")
        app.typeKey(.leftArrow, modifierFlags: [])
        XCTAssertTrue(
            isSoon { abs(handle.frame.midX - max(afterRight - 40, widestEdge)) <= 2 }, "the left arrow key should widen the detail panel")
        // Dragging past the minimum main page width should stop the detail column at the layout limit.
        let wider = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        wider.click(forDuration: 0.2, thenDragTo: wider.withOffset(CGVector(dx: widestEdge - handle.frame.midX - 12, dy: 0)))
        let row = element(app, "row:deploy")
        XCTAssertTrue(isSoon { row.isHittable }, "the page is still beside the panel")
        XCTAssertEqual(
            handle.frame.midX, widestEdge, accuracy: 2, "the page should retain its minimum width when the detail panel is at its widest")
        keepScreenshot(app, "fill-dragged-wide")
    }
}

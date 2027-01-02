// Checks the readability of a complex configuration in a window. Covers initially collapsed deep directories, the
// detail title and return position, distinguishing projects with identical names, and following links between tools
// that share a skill. Saves screenshots at key steps.

import AppKit
import XCTest

final class CrowdedHomeTests: XCTestCase {
    /// The time limit for the initial read and for the detail view to open.
    let patience: TimeInterval = 20

    /// UI tests run in another process and use this value to check the app's `Layout.pageWidth`.
    private let pageWidth: CGFloat = 920

    /// Locates an element by its stable accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Opens the shared skill's detail view and waits for its content.
    @MainActor
    private func openTheSkill(_ app: XCUIApplication) {
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        element(app, "kind:skills").click()
        XCTAssertTrue(element(app, "row:browser").waitForExistence(timeout: patience))
        element(app, "row:browser").click()
        let title = app.staticTexts["/browser"].firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: patience))
        // Even when the correct body appears in the accessibility tree, a click in the right column must never go to
        // the left column.
        XCTAssertTrue(isSoon { title.isHittable })
    }

    @MainActor
    func testADeepFolderStartsFoldedAndOpensLevelByLevel() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        openTheSkill(app)
        // The directory tree initially shows the top level and keeps deeper entries collapsed.
        XCTAssertTrue(element(app, "tree:SKILL.md").exists)
        XCTAssertTrue(element(app, "tree:learnings").exists)
        XCTAssertFalse(element(app, "tree:github").exists)
        XCTAssertFalse(element(app, "tree:repo-stats.js").exists)
        keepScreenshot(app, "crowded-skill")
        element(app, "tree:learnings").click()
        XCTAssertTrue(element(app, "tree:github").waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "tree:repo-stats.js").exists)
        element(app, "tree:github").click()
        XCTAssertTrue(element(app, "tree:manifest.json").waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-skill-opened")
    }

    @MainActor
    func testAFolderStaysOpenAfterGoingIntoOneOfItsFilesAndBack() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        openTheSkill(app)
        element(app, "tree:learnings").click()
        XCTAssertTrue(element(app, "tree:github").waitForExistence(timeout: patience))
        element(app, "tree:github").click()
        let file = element(app, "tree:manifest.json")
        XCTAssertTrue(file.waitForExistence(timeout: patience))
        // Scroll and click using window coordinates so XCTest doesn't first scroll the file row being measured back
        // into view.
        let window = app.mainWindow
        let origin = window.coordinate(withNormalizedOffset: .zero)
        func center(of frame: CGRect) -> XCUICoordinate {
            origin.withOffset(CGVector(dx: frame.midX - window.frame.minX, dy: frame.midY - window.frame.minY))
        }
        let top = file.frame
        center(of: top).scroll(byDeltaX: 0, deltaY: -120)
        let title = element(app, "panel:title")
        var previous = top
        // Click only after two measurements agree on the position. The title must have scrolled out of the body and the
        // file row must still be visible.
        guard
            isSoon({
                let now = file.frame
                defer { previous = now }
                return abs(now.minY - top.minY) > 1 && abs(now.minY - previous.minY) <= 1
                    && title.exists && file.isHittable && window.frame.contains(now)
            })
        else {
            return XCTFail(
                "the file row didn't settle after scrolling (initial Y \(top.minY), current Y \(previous.minY), title exists \(title.exists))"
            )
        }
        let before = previous
        // Reuse the same scroll viewport and target. Going back repeatedly must restore the position each time without
        // relying on a position left over from the previous control.
        for _ in 0..<2 {
            center(of: before).click()
            let text = app.showing("fake learnings/github/manifest.json")
            XCTAssertTrue(text.waitForExistence(timeout: patience))
            XCTAssertFalse(element(app, "tree:learnings").exists)
            // Restore the previously expanded directory when returning to the skill.
            element(app, "panel:back").click()
            let back = element(app, "tree:manifest.json")
            XCTAssertTrue(back.waitForExistence(timeout: patience))
            XCTAssertTrue(element(app, "tree:github").exists)
            // Going back rereads the skill body. The row can exist before layout finishes. Once restored, both the row
            // and the title must match their state when the user left.
            let restored = isSoon { abs(back.frame.minY - before.minY) <= 1 && title.exists }
            XCTAssertTrue(
                restored,
                "the file row should return to its previous position (initial Y \(top.minY), Y before leaving \(before.minY), Y on return \(back.frame.minY), title exists \(title.exists))"
            )
        }
        keepScreenshot(app, "crowded-back-to-open-folder")
    }

    @MainActor
    func testGoingBackReturnsToWhereTheBodyWasScrolledTo() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        openTheSkill(app)
        // Scroll to the end of the detail view to find the link in the body beyond the first screenful.
        app.staticTexts["/browser"].firstMatch.scroll(byDeltaX: 0, deltaY: -5000)
        // Locate the text view that holds the entire body.
        let body = app.showing(CrowdedHome.lastLine)
        XCTAssertTrue(body.waitForExistence(timeout: patience))
        let before = body.frame
        // Click the link on the last line of the body, avoiding the line numbers and the bottom edge of the view.
        body.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 1)).withOffset(CGVector(dx: 170, dy: -8)).click()
        let opened = app.showing("fake references/selectors.md")
        XCTAssertTrue(opened.waitForExistence(timeout: patience))
        element(app, "panel:back").click()
        // After going back, wait for the reloaded body to expand the detail view before checking that the link returns
        // to its previous reading position.
        XCTAssertTrue(body.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { abs(body.frame.minY - before.minY) <= 1 }, "the page is back at the link")
        keepScreenshot(app, "crowded-back-to-body")
    }

    @MainActor
    func testThePanelKeepsTheNameOnceItsTitleScrollsAway() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        openTheSkill(app)
        // The column header omits the duplicate name while the detail title is visible.
        XCTAssertFalse(element(app, "panel:title").exists)
        // The long body can scroll far enough to move the title out of the viewport.
        app.staticTexts["/browser"].firstMatch.scroll(byDeltaX: 0, deltaY: -900)
        XCTAssertTrue(element(app, "panel:title").waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-skill-scrolled")
    }

    @MainActor
    func testASkillBothToolsLinkToNamesTheOtherToolAndOpensItThere() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        openTheSkill(app)
        // The Claude Code skill details should indicate that Codex reads the same directory.
        let codex = element(app, "shared:codex")
        XCTAssertTrue(codex.waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-shared")
        // Following the sharing link should open the corresponding Codex item and allow a return to the same skill in
        // Claude Code.
        codex.click()
        XCTAssertTrue(element(app, "shared:claudeCode").waitForExistence(timeout: patience))
        XCTAssertTrue(app.staticTexts["~/.agents/skills/browser"].waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-shared-codex")
    }

    @MainActor
    func testAPluginSaysWhichMarketplaceItIsFromAndWhatItBrings() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:plugins").waitForExistence(timeout: patience))
        element(app, "kind:plugins").click()
        XCTAssertTrue(element(app, "row:typescript-lsp").waitForExistence(timeout: patience))
        element(app, "row:typescript-lsp").click()
        XCTAssertTrue(app.staticTexts["fake-market"].waitForExistence(timeout: patience))
        // Open the skill directly from the details of the plugin that provides it.
        let brought = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "brings:")).firstMatch
        XCTAssertTrue(brought.waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-plugin")
        brought.click()
        XCTAssertTrue(app.staticTexts["Type-check the project."].waitForExistence(timeout: patience))
    }

    @MainActor
    func testAServersVariablesAreListedOneUnderAnotherAndItsTokenStaysMasked() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        app.selectTool("Codex")
        XCTAssertTrue(element(app, "kind:codexMcp").waitForExistence(timeout: patience))
        element(app, "kind:codexMcp").click()
        XCTAssertTrue(element(app, "row:node_repl").waitForExistence(timeout: patience))
        element(app, "row:node_repl").click()
        // Each long variable name should retain its full corresponding value.
        XCTAssertTrue(app.staticTexts["NODE_REPL_NATIVE_PIPE_CONNECT_TIMEOUT_MS"].waitForExistence(timeout: patience))
        XCTAssertTrue(app.staticTexts["NODE_REPL_TRUSTED_CODE_PATHS"].exists)
        XCTAssertTrue(app.staticTexts["BROWSER_USE_API_TOKEN"].exists)
        try app.requireMask("not-a-real-token-crowded-home")
        // Give the field name and value separate lines with matching left edges so the two columns don't squeeze each
        // other.
        let name = app.staticTexts["NODE_REPL_NATIVE_PIPE_CONNECT_TIMEOUT_MS"].firstMatch.frame
        let value = app.staticTexts["1000"].firstMatch.frame
        XCTAssertLessThanOrEqual(name.maxY, value.minY)
        XCTAssertEqual(name.minX, value.minX, accuracy: 1)
        // For variables spanning multiple lines, the field label must align with the first item and never fall below
        // the last variable.
        let label = app.staticTexts["Variables"].firstMatch
        XCTAssertTrue(label.exists)
        XCTAssertEqual(label.frame.minY, name.minY, accuracy: 3)
        keepScreenshot(app, "crowded-variables")
    }

    @MainActor
    func testAWideWindowKeepsThePageInOneColumn() throws {
        let app = try CrowdedHome.app(for: self)
        app.launch()
        app.selectTool("Codex")
        let instructions = element(app, "kind:codexInstructions")
        XCTAssertTrue(instructions.waitForExistence(timeout: patience))
        instructions.click()
        let row = element(app, "row:AGENTS.md")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        let window = app.mainWindow
        let original = window.frame
        let minimumWidth: CGFloat = 1300
        // Grab the edge one point inside the window frame and drag horizontally to adjust the actual system window
        // width.
        func dragEdge(right: Bool, to x: CGFloat) {
            let delta = x - (right ? window.frame.maxX : window.frame.minX)
            guard abs(delta) >= 1 else { return }
            let edge = window.coordinate(withNormalizedOffset: CGVector(dx: right ? 1 : 0, dy: 0.5))
                .withOffset(CGVector(dx: right ? -1 : 1, dy: 0))
            edge.click(forDuration: 0.2, thenDragTo: edge.withOffset(CGVector(dx: delta, dy: 0)))
        }
        defer {
            dragEdge(right: false, to: original.minX)
            dragEdge(right: true, to: original.maxX)
        }
        if original.width <= minimumWidth {
            // XCTest measures coordinates from the top left of the main screen and NSScreen from the bottom left.
            // Choose the screen containing the window.
            let screens = NSScreen.screens
            let main = try XCTUnwrap(screens.first)
            let center = CGPoint(x: original.midX, y: main.frame.maxY - original.midY)
            let desktop = try XCTUnwrap(screens.first { $0.frame.contains(center) }).visibleFrame
            try XCTSkipUnless(desktop.width > minimumWidth, "this screen doesn't have enough usable width to test a wide window")
            let target = min(minimumWidth + 50, desktop.width)
            dragEdge(right: true, to: min(desktop.maxX, original.minX + target))
            if window.frame.width <= minimumWidth {
                dragEdge(right: false, to: max(desktop.minX, window.frame.maxX - target))
            }
        }
        XCTAssertTrue(
            isSoon { window.frame.width > minimumWidth },
            "the window should be wider than 1300 points but is \(window.frame.width) points wide")
        // After the detail view closes, list rows still fit within the main page's column width.
        XCTAssertLessThanOrEqual(row.frame.width, pageWidth)
        keepScreenshot(app, "crowded-wide")
    }

    @MainActor
    func testProjectsWithTheSameNameSayWhereTheyAre() throws {
        let app = try CrowdedHome.app(for: self, language: "zh-Hans")
        app.launch()
        XCTAssertTrue(app.outlines.staticTexts["概览"].waitForExistence(timeout: patience))
        app.selectProject("app", path: "~/work/app")
        XCTAssertTrue(app.showing("~/work/app").waitForExistence(timeout: patience))
        app.selectProject("app", path: "~/side/app")
        XCTAssertTrue(app.showing("~/side/app").waitForExistence(timeout: patience))
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(app.showing("~/work/app").waitForExistence(timeout: patience))
        keepScreenshot(app, "crowded-tabs-zh")
    }
}

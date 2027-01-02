import XCTest

@MainActor
final class ReviewLifetimeUITests: XCTestCase {
    private let timeout: TimeInterval = 20

    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func activate(_ app: XCUIApplication, _ id: String, line: UInt = #line) {
        let target = element(app, id)
        guard target.waitForExistence(timeout: timeout), isSoon({ target.isEnabled }) else {
            return XCTFail(id, line: line)
        }
        target.click()
    }

    /// Long diffs are built on demand. Scrolls until the button appears in the window before clicking it.
    private func scroll(_ app: XCUIApplication, to id: String) {
        let page = app.mainWindow.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.6))
        for _ in 0..<60 where !element(app, id).exists || !element(app, id).isHittable { page.scroll(byDeltaX: 0, deltaY: -600) }
    }

    private func start(_ mode: String) throws -> XCUIApplication {
        let app = try ReviewHome.app(for: self, mode: mode, language: "en")
        app.launch()
        activate(app, "module:improve")
        activate(app, "session-check:\(ReviewHome.coupon)")
        activate(app, "sessions:review")
        return app
    }

    func testClosingAndReopeningTheModuleCanStartAnotherReview() throws {
        let app = try start("slow")
        XCTAssertTrue(element(app, "review:progress").waitForExistence(timeout: timeout))
        app.typeKey(",", modifierFlags: .command)
        activate(app, "settings:improve")
        XCTAssertTrue(element(app, "module:improve").waitForNonExistence(timeout: timeout))
        try ReviewHome.setMode("normal", in: app)
        activate(app, "settings:improve")
        app.typeKey("w", modifierFlags: .command)
        activate(app, "improve:sessions")
        activate(app, "session-check:\(ReviewHome.coupon)")
        activate(app, "sessions:review")
        XCTAssertTrue(element(app, "suggestion:accept").waitForExistence(timeout: timeout))
    }

    func testClosingTheWindowKeepsTheReviewAliveForAnotherWindow() throws {
        let app = try start("slow")
        XCTAssertTrue(element(app, "review:progress").waitForExistence(timeout: timeout))
        app.typeKey("w", modifierFlags: .command)
        XCTAssertTrue(element(app, "review:progress").waitForNonExistence(timeout: timeout))
        app.typeKey("n", modifierFlags: .command)
        XCTAssertTrue(element(app, "module:improve").waitForExistence(timeout: timeout))
        if !element(app, "improve:suggestions").exists { activate(app, "module:improve") }
        activate(app, "improve:suggestions")
        activate(app, "review:cancel")
        XCTAssertTrue(element(app, "review:progress").waitForNonExistence(timeout: timeout))
    }

    func testUndoConfirmationOnlyAppliesToTheVersionShownInItsWindow() throws {
        let app = try start("normal")
        let original = try ReviewHome.contents(ReviewHome.project, in: app)
        let result = "result:\(ReviewHome.title)"
        activate(app, "suggestion:accept")
        activate(app, "improve:results")
        activate(app, result)
        XCTAssertTrue(element(app, "result:undo").waitForExistence(timeout: timeout))
        try TestEnvironment.write(original + "First edit.\n", to: ReviewHome.project, for: app)
        activate(app, "result:undo")
        XCTAssertTrue(app.showing("+ First edit.").waitForExistence(timeout: timeout))

        let latest = original + "Second edit.\n"
        try TestEnvironment.write(latest, to: ReviewHome.project, for: app)
        app.typeKey("n", modifierFlags: .command)
        let windows = app.windows.containing(.button, identifier: "settings:open")
        guard isSoon({ windows.count == 2 }) else { return XCTFail("Missing second window") }
        for id in ["module:improve", "improve:results", result, "result:undo"] {
            let control = app.mainWindow.descendants(matching: .any).matching(identifier: id).firstMatch
            guard control.waitForExistence(timeout: timeout), isSoon({ control.isEnabled }) else { return XCTFail(id) }
            control.click()
        }
        XCTAssertTrue(app.showing("+ Second edit.").waitForExistence(timeout: timeout))
        app.typeKey("w", modifierFlags: .command)
        guard isSoon({ windows.count == 1 }) else { return XCTFail("Second window did not close") }
        XCTAssertTrue(app.showing("+ First edit.").exists)
        activate(app, "result:conflict:restore")
        XCTAssertTrue(app.showing("+ Second edit.").waitForExistence(timeout: timeout))
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), latest)
        activate(app, "result:conflict:restore")
        XCTAssertTrue(element(app, "suggestion:accept").waitForExistence(timeout: timeout))
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), original)
    }

    func testANewConflictReplacesALongDifferenceThatWasExpanded() throws {
        let app = try start("normal")
        let original = try ReviewHome.contents(ReviewHome.project, in: app)
        let edits = { (name: String) in (1...450).map { "\(name) \($0).\n" }.joined() }
        activate(app, "suggestion:accept")
        activate(app, "improve:results")
        activate(app, "result:\(ReviewHome.title)")
        XCTAssertTrue(element(app, "result:undo").waitForExistence(timeout: timeout))
        try TestEnvironment.write(original + edits("First edit"), to: ReviewHome.project, for: app)
        activate(app, "result:undo")
        // The page scrolls to the buttons. Only the lines of the long diff near the viewport are laid out.
        XCTAssertTrue(app.showing("+ First edit").waitForExistence(timeout: timeout))
        XCTAssertTrue(app.showing("Later edits are lost, including any not shown here.").exists)
        scroll(app, to: "diff:all")
        activate(app, "diff:all")
        XCTAssertTrue(element(app, "diff:all").waitForNonExistence(timeout: timeout))

        let latest = original + edits("Second edit")
        try TestEnvironment.write(latest, to: ReviewHome.project, for: app)
        scroll(app, to: "result:conflict:restore")
        activate(app, "result:conflict:restore")
        XCTAssertTrue(app.showing("+ Second edit").waitForExistence(timeout: timeout))
        XCTAssertFalse(app.showing("+ First edit").exists)
        XCTAssertEqual(try ReviewHome.contents(ReviewHome.project, in: app), latest)
    }

    func testQuitDuringAnActiveChange() throws {
        let app = try start("slow-change")
        activate(app, "suggestion:accept")
        activate(app, "improve:results")
        activate(app, "result:\(ReviewHome.title)")
        XCTAssertTrue(element(app, "result:cancel").waitForExistence(timeout: timeout))
        app.typeKey("q", modifierFlags: .command)
        XCTAssertTrue(app.wait(for: .notRunning, timeout: timeout))
    }
}

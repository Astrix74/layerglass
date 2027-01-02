// Operates the real system menu bar on a disposable user desktop. Restores the window without calling the test
// framework's app activation method.
import XCTest

final class StatusMenuTests: XCTestCase {
    /// The time limit applies both to a cold launch and to bringing the app back to the foreground.
    private let patience: TimeInterval = 15

    /// Uses the unique restore command to locate the same group of menu items without matching the main menu. No
    /// unmasked values appear in the window during the screenshot.
    @MainActor private func menu(_ app: XCUIApplication, reveal: String = "Show Layerglass") throws -> XCUIElement {
        let button = app.statusIcon
        guard button.waitForExistence(timeout: patience) else { throw Failure.noItem }
        button.click()
        let menu = app.menus.containing(.menuItem, identifier: reveal).firstMatch
        guard menu.waitForExistence(timeout: patience) else { throw Failure.noMenu }
        return menu
    }

    /// Prevents failure messages from serializing the entire window tree with its configuration data.
    private enum Failure: Error { case noItem, noMenu }

    /// After closing the window, the user can return to the same place. Content revealed for one-time viewing must stay
    /// hidden.
    @MainActor func testStatusMenuRestoresDetailWithMaskAndSearchAfterClosing() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let settings = app.descendants(matching: .any)["kind:settings"].firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: patience))
        settings.click()
        app.descendants(matching: .any)["row:env"].firstMatch.click()
        let show = try app.revealFixtureToken(timeout: patience)
        XCTAssertTrue(isSoon { app.displaysValue("not-a-real-token-synthetic") })
        app.typeKey("w", modifierFlags: .command)
        XCTAssertTrue(app.mainWindow.waitForNonExistence(timeout: patience))
        try menu(app).menuItems["Show Layerglass"].firstMatch.click()
        let row = app.descendants(matching: .any)["row:env"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertFalse(app.displaysValue("not-a-real-token-synthetic"))
        XCTAssertFalse(show.exists)
        row.click()
        XCTAssertTrue(show.waitForExistence(timeout: patience))
        try app.requireMask("not-a-real-token-synthetic")
        XCTAssertEqual(app.windows.containing(.outline, identifier: nil).count, 1)
        app.typeKey("m", modifierFlags: .command)
        XCTAssertTrue(isSoon { !show.isHittable })
        try menu(app).menuItems["Search"].firstMatch.click()
        let field = app.descendants(matching: .any)["search:field"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        app.typeText("trial")
        XCTAssertTrue(isSoon { field.value as? String == "trial" })
    }

    /// Repeatedly toggles the icon after leaving Settings. Canceling the system picker keeps the user on the original
    /// Overview page.
    @MainActor func testStatusVisibilityAndProjectChooser() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let overview = app.buttons["overview:claudeCode"]
        XCTAssertTrue(overview.waitForExistence(timeout: patience))
        let commands = try menu(app)
        keepScreenshot(of: commands, "menu-bar")
        commands.menuItems["Settings…"].firstMatch.click()
        let toggle = app.descendants(matching: .any)["settings:menuBar"].firstMatch
        XCTAssertTrue(toggle.waitForExistence(timeout: patience))
        toggle.click()
        XCTAssertTrue(isSoon { !app.statusIcon.exists })
        app.terminate()
        app.launch()
        XCTAssertTrue(overview.waitForExistence(timeout: patience))
        XCTAssertFalse(app.statusIcon.exists)
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(toggle.waitForExistence(timeout: patience))
        toggle.click()
        XCTAssertTrue(isSoon { app.statusIcon.exists })
        app.typeKey("w", modifierFlags: .command)
        app.typeKey("h", modifierFlags: .command)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: patience))
        try menu(app).menuItems["Inspect project…"].firstMatch.click()
        _ = try app.folderConfirmation(timeout: patience)
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { overview.isHittable })
        app.typeKey("m", modifierFlags: .command)
        XCTAssertTrue(isSoon { !overview.isHittable })
        try menu(app).menuItems["Inspect project…"].firstMatch.click()
        let confirm = try app.folderConfirmation(timeout: patience)
        XCTAssertTrue(isSoon { confirm.isHittable })
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !confirm.exists && overview.isHittable })
        app.typeKey("o", modifierFlags: .command)
        _ = try app.folderConfirmation(timeout: patience)
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { overview.isHittable })
    }

    /// The Chinese menu uses the app's localization and can quit the app directly without leaving a second process
    /// running.
    @MainActor func testChineseMenuCanQuit() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode"].waitForExistence(timeout: patience))
        let commands = try menu(app, reveal: "显示层镜")
        XCTAssertTrue(commands.menuItems["搜索"].exists)
        keepScreenshot(of: commands, "menu-bar-zh")
        commands.menuItems["退出层镜"].firstMatch.click()
        XCTAssertTrue(app.wait(for: .notRunning, timeout: patience))
    }
}

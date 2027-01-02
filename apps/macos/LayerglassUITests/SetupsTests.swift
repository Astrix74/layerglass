// Tests discovering and switching setups, restoring the selection across launches, adding and removing registrations
// manually, and changing appearance in an isolated home folder. Each case uses its own files. Selected cases save
// screenshots.

import XCTest

final class SetupsTests: XCTestCase {
    /// The time limit for the initial read and for switching setups.
    let patience: TimeInterval = 20

    /// Locates an element in the window by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Creates a second Claude setup at ~/orca, points CLAUDE_CONFIG_DIR in .zshrc to it, and gives its instructions
    /// file a unique title.
    @MainActor
    private func addOrcaSetup(for app: XCUIApplication) throws {
        try TestEnvironment.write("export CLAUDE_CONFIG_DIR=\"$HOME/orca\"\n", to: ".zshrc", for: app)
        try TestEnvironment.write("{ \"model\": \"haiku\" }\n", to: "orca/settings.json", for: app)
        try TestEnvironment.write("# Orca setup\n\nThe second Claude Code setup.\n", to: "orca/CLAUDE.md", for: app)
    }

    /// Simulates a previous registration of ~/work/other-claude and writes a recognizable Claude configuration there.
    @MainActor
    private func addAddedFolder(for app: XCUIApplication) throws {
        try TestEnvironment.write("{ \"model\": \"opus\" }\n", to: "work/other-claude/settings.json", for: app)
        let folder = try TestEnvironment.home(of: app).appendingPathComponent("work/other-claude").path
        let list = String(data: try JSONEncoder().encode([folder]), encoding: .utf8) ?? "[]"
        try TestEnvironment.write(
            list, to: "Library/Application Support/io.github.astrix74.layerglass/added-folders.json", for: app)
    }

    @MainActor
    func testASetupWithAVeryLongPathStaysInsideThePageHeader() throws {
        let app = try TestEnvironment.app(for: self)
        // Use a fictional app ID and directory to simulate a long third-party configuration path.
        let long = "Library/Application Support/some-agent-app/claude-profiles/0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b/home"
        try TestEnvironment.write("export CLAUDE_CONFIG_DIR=\"$HOME/\(long)\"\n", to: ".zshrc", for: app)
        try TestEnvironment.write(
            "{ \"model\": \"haiku\", \"env\": { \"ANTHROPIC_BASE_URL\": \"https://gateway.example.test\" } }\n",
            to: "\(long)/settings.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        let menu = element(app, "setup:menu")
        XCTAssertTrue(menu.waitForExistence(timeout: patience))
        menu.click()
        let item = app.menuItems["~/\(long)"]
        XCTAssertTrue(item.waitForExistence(timeout: patience))
        item.click()
        // After switching, only the setup path remains in the title area. Overview shows the provider. A long path must
        // fit inside the window without pushing out the help button.
        XCTAssertTrue(
            isSoon {
                menu.label.contains("0f1e2d3c") || menu.title.contains("0f1e2d3c")
                    || ((menu.value as? String) ?? "").contains("0f1e2d3c")
            })
        XCTAssertTrue(app.mainWindow.frame.contains(menu.frame))
        XCTAssertTrue(app.mainWindow.frame.contains(element(app, "kind:about").frame))
        XCTAssertFalse(app.staticTexts["gateway.example.test"].exists)
        element(app, "kind:summary").click()
        let row = element(app, "overview:claudeCode:~/\(long)")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(
            row.label.contains("gateway.example.test")
                || app.staticTexts["gateway.example.test"].exists, row.label)
        XCTAssertTrue(app.mainWindow.frame.contains(row.frame))
        keepScreenshot(app, "setups-long-path")
    }

    @MainActor
    func testASetupFromTheShellFileIsSwitchedToAndRemembered() throws {
        let app = try TestEnvironment.app(for: self)
        try addOrcaSetup(for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        let menu = element(app, "setup:menu")
        XCTAssertTrue(menu.waitForExistence(timeout: patience))
        menu.click()
        let orca = app.menuItems["~/orca"]
        XCTAssertTrue(orca.waitForExistence(timeout: patience))
        keepScreenshot(app, "setups-menu")
        orca.click()
        let claudeMd = element(app, "row:CLAUDE.md")
        XCTAssertTrue(claudeMd.waitForExistence(timeout: patience))
        XCTAssertTrue(claudeMd.label.contains("Orca setup"), claudeMd.label)
        keepScreenshot(app, "setups-orca")
        // Relaunching with the same temporary home folder should restore the previously selected setup.
        app.terminate()
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        let again = element(app, "row:CLAUDE.md")
        XCTAssertTrue(again.waitForExistence(timeout: patience))
        XCTAssertTrue(again.label.contains("Orca setup"), again.label)
    }

    @MainActor
    func testAnAddedFolderIsListedInSettingsAndRemovedThere() throws {
        let app = try TestEnvironment.app(for: self)
        try addAddedFolder(for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(element(app, "setup:menu").waitForExistence(timeout: patience))
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        element(app, "settings:folders").click()
        let remove = element(app, "settings:remove:~/work/other-claude")
        XCTAssertTrue(remove.waitForExistence(timeout: patience))
        keepScreenshot(app, "settings-added")
        remove.click()
        XCTAssertTrue(app.staticTexts["None yet"].waitForExistence(timeout: patience))
        // At the point where the user removes the registration, show a message explaining that the directory remains on
        // disk.
        XCTAssertTrue(
            app.staticTexts["No longer shown. Nothing in the folder changed"].waitForExistence(timeout: patience))
        // With only one setup left, the menu still offers a way to add another and shows the current setup's name.
        XCTAssertTrue(element(app, "setup:menu").exists)
    }

    @MainActor
    func testAMissingRegisteredFolderCanStillBeRemoved() throws {
        let app = try TestEnvironment.app(for: self)
        let folder = try TestEnvironment.home(of: app).appendingPathComponent("work/missing").path
        let list = String(data: try JSONEncoder().encode([folder]), encoding: .utf8) ?? "[]"
        try TestEnvironment.write(list, to: "Library/Application Support/io.github.astrix74.layerglass/added-folders.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        element(app, "settings:folders").click()
        let remove = element(app, "settings:remove:~/work/missing")
        XCTAssertTrue(remove.waitForExistence(timeout: patience))
        XCTAssertTrue(app.staticTexts["No readable configuration found"].exists)
        keepScreenshot(app, "settings-missing-folder")
        remove.click()
        XCTAssertTrue(app.staticTexts["None yet"].waitForExistence(timeout: patience))
    }

    @MainActor
    func testAnOverviewRowOpensItsSetup() throws {
        let app = try TestEnvironment.app(for: self)
        try addOrcaSetup(for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        XCTAssertTrue(element(app, "setup:menu").waitForExistence(timeout: patience))
        app.outlines.staticTexts["Overview"].click()
        let orca = element(app, "overview:claudeCode:~/orca")
        XCTAssertTrue(orca.waitForExistence(timeout: patience))
        orca.click()
        let claudeMd = element(app, "row:CLAUDE.md")
        XCTAssertTrue(claudeMd.waitForExistence(timeout: patience))
        XCTAssertTrue(claudeMd.label.contains("Orca setup"), claudeMd.label)
    }

    @MainActor
    func testTemporaryProjectSurvivesScopeChangesUntilExplicitlyClosed() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("# Temporary\n", to: "work/inspection/CLAUDE.md", for: app)
        let folder = try TestEnvironment.home(of: app).appendingPathComponent("work/inspection").path
        app.launch()
        let picker = element(app, "scope:choose")
        enum ScopeFailure: Error { case cannotChoose, cannotInspect }
        let preview = element(app, "scope:preview")
        @MainActor func openPanel() throws -> XCUIElement {
            guard picker.waitForExistence(timeout: patience),
                isSoon({ picker.isEnabled && picker.isHittable })
            else {
                throw ScopeFailure.cannotChoose
            }
            picker.click()
            guard preview.waitForExistence(timeout: patience),
                isSoon({ preview.isEnabled && preview.isHittable })
            else {
                throw ScopeFailure.cannotInspect
            }
            preview.click()
            return try app.folderConfirmation(timeout: patience)
        }
        let firstConfirmation = try openPanel()
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(firstConfirmation.waitForNonExistence(timeout: patience))
        XCTAssertFalse(element(app, "project:endPreview").exists)
        let confirm = try openPanel()
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(folder + "\r")
        guard isSoon({ confirm.exists && confirm.isEnabled && confirm.isHittable }) else {
            return XCTFail("couldn't click the system confirmation button to view the project temporarily")
        }
        confirm.click()
        let end = element(app, "project:endPreview")
        XCTAssertTrue(end.waitForExistence(timeout: patience))
        picker.click()
        element(app, "scope:local").click()
        XCTAssertTrue(end.waitForNonExistence(timeout: patience))
        app.selectProject("inspection")
        XCTAssertTrue(end.waitForExistence(timeout: patience))
        end.click()
        XCTAssertTrue(end.waitForNonExistence(timeout: patience))
        picker.click()
        XCTAssertTrue(element(app, "scope:filter").waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "scope:endPreview").exists)
        XCTAssertFalse(element(app, "project:inspection").exists)
    }

    @MainActor
    func testAFolderPickedInTheOpenPanelBecomesASetup() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("{ \"model\": \"opus\" }\n", to: "work/picked/settings.json", for: app)
        let folder = try TestEnvironment.home(of: app).appendingPathComponent("work/picked").path
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        element(app, "settings:folders").click()
        let add = element(app, "settings:addFolder")
        XCTAssertTrue(add.waitForExistence(timeout: patience))
        add.click()
        // Go directly to the target folder in the system picker and confirm the addition.
        let confirm = try app.folderConfirmation(timeout: patience)
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(folder + "\r")
        // The system also puts a button with the same name in the Touch Bar. Click the visible confirmation button
        // inside the picker.
        guard isSoon({ confirm.exists && confirm.isEnabled && confirm.isHittable }) else {
            return XCTFail("the confirmation button in the system file picker never became clickable")
        }
        confirm.click()
        // Confirmation closes Settings and switches the tool page to the new setup. The menu still lets the user switch
        // back.
        XCTAssertTrue(add.waitForNonExistence(timeout: patience), "Settings closed")
        let menu = element(app, "setup:menu")
        XCTAssertTrue(menu.waitForExistence(timeout: patience))
        // Depending on the system's accessibility representation, menu text may appear in `label`, `title`, or `value`.
        let words = [menu.label, menu.title, (menu.value as? String) ?? ""].joined(separator: " ")
        XCTAssertTrue(words.contains("~/work/picked"), words)
        keepScreenshot(app, "settings-picked")
        // The newly registered folder should appear among the added folders in Settings.
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        if !element(app, "settings:addFolder").exists { element(app, "settings:folders").click() }
        XCTAssertTrue(element(app, "settings:remove:~/work/picked").waitForExistence(timeout: patience))
        app.typeKey("w", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForNonExistence(timeout: patience))
    }

    @MainActor
    func testTheAppearanceCanBeSetToDark() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        app.typeKey(",", modifierFlags: .command)
        let dark = app.radioButtons["Dark"]
        XCTAssertTrue(dark.waitForExistence(timeout: patience))
        // Set the temporary preferences to light mode before switching to dark mode so the result doesn't depend on the
        // host's original appearance.
        app.radioButtons["Light"].click()
        let settings = app.windows.containing(NSPredicate(format: "label == %@", "Dark")).firstMatch
        XCTAssertTrue(isSoon { settings.brightness > 0.5 }, "the settings window is light")
        dark.click()
        // The selected option has an accessibility value of 1. The window should switch to dark mode immediately.
        XCTAssertEqual((dark.value as? NSNumber)?.intValue, 1)
        XCTAssertTrue(isSoon { settings.brightness < 0.5 }, "the settings window is dark")
        keepScreenshot(app, "settings-dark")
    }
}

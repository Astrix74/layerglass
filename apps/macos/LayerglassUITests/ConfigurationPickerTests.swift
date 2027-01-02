// Checks discovery and selection of tools from local configuration. Uses only a temporary home folder and starts no
// services.
import XCTest

final class ConfigurationPickerTests: XCTestCase {
    /// The tool and installation fixtures share a temporary system directory so apps on the test machine don't affect
    /// the expected order.
    @MainActor private func isolatedApp() throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: self)
        let system = try TestEnvironment.home(of: app).deletingLastPathComponent().appendingPathComponent("system")
        try FileManager.default.createDirectory(at: system, withIntermediateDirectories: true)
        app.launchEnvironment["LAYERGLASS_TEST_SYSTEM_ROOT"] = system.path
        return app
    }

    /// Two installations of one product. Before and after switching, the version and search results must match the
    /// respective configuration source.
    @MainActor func testOpenCodeDesktopAndCLIUseDifferentSources() throws {
        let app = try isolatedApp()
        try TestEnvironment.write(
            #"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>OpenCode</string><key>CFBundleShortVersionString</key><string>1.2.3</string></dict></plist>"#,
            to: "Applications/OpenCode.app/Contents/Info.plist", for: app)
        try TestEnvironment.write("fixture", to: "Applications/OpenCode.app/Contents/MacOS/OpenCode", for: app)
        try TestEnvironment.write(
            #"{"name":"@opencode/cli","version":"2.1.0"}"#,
            to: ".npm-global/lib/node_modules/@opencode/cli/package.json", for: app)
        try TestEnvironment.write("{}", to: ".config/opencode/opencode.json", for: app)
        try TestEnvironment.write(#"{"theme":"distinctterminal"}"#, to: ".config/opencode/tui.json", for: app)
        app.launch()
        let ui = app.descendants(matching: .any)
        XCTAssertTrue(ui["overview:claudeCode"].firstMatch.waitForExistence(timeout: 20))
        app.selectTool("OpenCode")
        XCTAssertTrue(app.showing("1.2.3").waitForExistence(timeout: 10))
        let clients = ui["toolbar:clients"].firstMatch
        XCTAssertTrue(clients.waitForExistence(timeout: 10))
        let field = ui["search:field"].firstMatch
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText("distinctterminal")
        XCTAssertTrue(app.staticTexts["No matches"].firstMatch.waitForExistence(timeout: 10))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(field.waitForNonExistence(timeout: 10))
        clients.click()
        let cli = app.menuItems.matching(
            NSPredicate(
                format: "title CONTAINS %@ OR label CONTAINS %@", "2.1.0", "2.1.0")
        ).firstMatch
        guard cli.waitForExistence(timeout: 5) else { return XCTFail("the standalone CLI is missing") }
        cli.click()
        XCTAssertTrue(app.showing("2.1.0").waitForExistence(timeout: 10))
        XCTAssertTrue(isSoon { clients.exists && clients.isEnabled })
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.typeText("distinctterminal")
        let line = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "distinctterminal")).firstMatch
        guard line.waitForExistence(timeout: 10) else { return XCTFail("the CLI terminal setting didn't appear in search results") }
        line.click()
        XCTAssertTrue(app.showing("tui.json").waitForExistence(timeout: 10))
        // The new window uses the default desktop app. The original window keeps the standalone CLI just selected.
        XCTAssertFalse(app.showing("1.2.3").exists)
        app.typeKey("n", modifierFlags: .command)
        let windows = app.windows.containing(.button, identifier: "settings:open")
        XCTAssertTrue(isSoon { windows.count == 2 })
        app.selectTool("OpenCode")
        XCTAssertTrue(app.showing("1.2.3").waitForExistence(timeout: 10))
        XCTAssertTrue(app.showing("tui.json").exists)
    }

    @MainActor func testToolMenuSwitchesBetweenDiscoveredConfigurations() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write("{\"model\":\"synthetic\"}", to: ".config/opencode/opencode.json", for: app)
        app.launch()
        let ui = app.descendants(matching: .any)
        XCTAssertTrue(app.buttons["overview:claudeCode:~/.claude"].waitForExistence(timeout: 20))
        app.selectTool("OpenCode")
        XCTAssertTrue(ui["overview:openCode"].firstMatch.waitForExistence(timeout: 10))
        app.selectTool("Codex")
        XCTAssertTrue(app.buttons["overview:codex"].waitForExistence(timeout: 10))
        XCTAssertFalse(ui["overview:openCode"].firstMatch.exists)
    }

    /// Uses a unique name so a text match in another tool can't be mistaken for Kimi's server item.
    @MainActor func testKimiSearchOpensTheRegisteredDeclaration() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            #"{"mcpServers":{"kilndocs":{"command":"fixture"}}}"#,
            to: ".kimi-code/mcp.json", for: app)
        app.launch()
        let ui = app.descendants(matching: .any)
        XCTAssertTrue(app.buttons["overview:claudeCode"].firstMatch.waitForExistence(timeout: 20))
        app.selectTool("Kimi Code")
        XCTAssertTrue(ui["overview:kimiCode"].firstMatch.waitForExistence(timeout: 10))
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(ui["search:field"].firstMatch.waitForExistence(timeout: 10))
        app.typeText("kilndocs")
        let result = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "kilndocs")).firstMatch
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        result.click()
        XCTAssertTrue(app.showing("~/.kimi-code/mcp.json").waitForExistence(timeout: 10))
    }

    /// When a tool is found only in a project, users must be able to open its declaration. The tool must disappear from
    /// the local tool menu when access is revoked.
    @MainActor func testProjectOnlyKimiDeclarationCanBeOpenedAndRevoked() throws {
        let app = try TestEnvironment.app(for: self)
        let ui = app.descendants(matching: .any)
        try TestEnvironment.write(
            #"{"mcpServers":{"drykiln":{"command":"fixture"}}}"#,
            to: "work/kiln/.kimi-code/mcp.json", for: app)
        let folder = try TestEnvironment.home(of: app).appendingPathComponent("work/kiln").path
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode"].firstMatch.waitForExistence(timeout: 20))
        app.typeKey("o", modifierFlags: .command)
        let confirm = try app.folderConfirmation(timeout: 15)
        app.typeKey("g", modifierFlags: [.command, .shift])
        app.typeText(folder + "\r")
        guard isSoon({ confirm.exists && confirm.isEnabled && confirm.isHittable }) else {
            return XCTFail("the system folder picker wasn't ready")
        }
        confirm.click()
        let end = ui["project:endPreview"].firstMatch
        XCTAssertTrue(end.waitForExistence(timeout: 15))
        app.selectTool("Kimi Code")
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(ui["search:field"].firstMatch.waitForExistence(timeout: 10))
        app.typeText("drykiln")
        let result = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "drykiln")).firstMatch
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        result.click()
        XCTAssertTrue(app.showing("work/kiln/.kimi-code/mcp.json").waitForExistence(timeout: 10))
        XCTAssertTrue(isSoon { end.isHittable })
        end.click()
        XCTAssertTrue(end.waitForNonExistence(timeout: 15))
        app.toolMenu.click()
        XCTAssertTrue(app.menuItems["Claude Code"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(app.menuItems["Kimi Code"].firstMatch.exists)
        app.typeKey(.escape, modifierFlags: [])
    }

    @MainActor func testOnlyOpenCodeOpensDirectlyWithoutAPlaceholderTool() throws {
        let app = try TestEnvironment.app(for: self)
        let system = try TestEnvironment.home(of: app).deletingLastPathComponent().appendingPathComponent("system")
        try FileManager.default.createDirectory(at: system, withIntermediateDirectories: true)
        app.launchEnvironment["LAYERGLASS_TEST_SYSTEM_ROOT"] = system.path
        let home = try TestEnvironment.home(of: app)
        for path in [".claude", ".claude.json", ".codex"] {
            try FileManager.default.removeItem(at: home.appendingPathComponent(path))
        }
        try TestEnvironment.write("{}", to: ".config/opencode/opencode.json", for: app)
        app.launch()
        let ui = app.descendants(matching: .any)
        XCTAssertTrue(ui["overview:openCode"].firstMatch.waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["overview:openCode:~/.config/opencode"].waitForExistence(timeout: 10))
    }
}

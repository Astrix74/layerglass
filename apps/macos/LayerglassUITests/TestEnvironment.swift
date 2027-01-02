// The test runner builds each scenario in a temporary home folder. The app still uses the system mount table and system
// preferences. Cleanup removes only this folder.

import AppKit
import Foundation
import XCTest

/// Rechecks the condition every 0.1 seconds to give the window time to appear and short animations time to finish.
@MainActor func isSoon(_ condition: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(5)
    while Date() < deadline {
        if condition() { return true }
        Thread.sleep(forTimeInterval: 0.1)
    }
    return condition()
}

extension XCUIElement {
    private enum DisclosureFailure: Error { case unmaskedValue }

    /// Stops the test case immediately if masking or reading the snapshot fails so later steps can't save screenshots
    /// containing plaintext secrets.
    @MainActor func requireMask(_ raw: String) throws {
        let tree = try snapshot()
        if tree.first(matching: { $0.includes(raw) }) != nil { throw DisclosureFailure.unmaskedValue }
    }

    /// Checks revealed values only in memory. Two leaves in a merged configuration can have the same name, so each
    /// value must match exactly within its own row.
    @MainActor func displaysValue(_ raw: String, exact: Bool = false) -> Bool {
        guard let tree = try? snapshot() else { return false }
        return tree.first {
            exact ? $0.label == raw || $0.value as? String == raw : $0.includes(raw)
        } != nil
    }
}

extension NSPredicate {
    /// Matches the specified text in a label or value. Compares values only for the control types below. Other values
    /// may be numbers or controls, and searching them as text throws an error that leaves the macOS 26 test framework
    /// waiting until timeout. Converting values to text avoids the error but preserves only the start of long text. The
    /// framework reads the full text only when comparing `value` directly.
    @MainActor static func showing(_ text: String) -> NSPredicate {
        let worded: [XCUIElement.ElementType] = [
            .staticText, .textView, .textField, .searchField, .secureTextField, .comboBox, .popUpButton, .menuButton,
        ]
        return NSPredicate(
            format: "label CONTAINS %@ OR (elementType IN %@ AND value CONTAINS %@)", text, worded.map(\.rawValue), text)
    }
}

extension XCTestCase {
    /// Saves a screenshot of the frontmost window under the given name in the test results.
    @MainActor func keepScreenshot(_ app: XCUIApplication, _ name: String) {
        keepScreenshot(of: app.windows.firstMatch, name)
    }

    @MainActor func keepScreenshot(of target: XCUIElement, _ name: String) {
        let shot = XCTAttachment(screenshot: target.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

extension XCUIApplication {
    /// Searches accessibility labels and values to cover merged rows and text views containing the entire body.
    @MainActor func showing(_ text: String) -> XCUIElement {
        descendants(matching: .any).matching(.showing(text)).firstMatch
    }

    /// The fixture token starts in the first screenful of the detail view. Checks masking first, then clicks where the
    /// button actually intersects the current window. On macOS, calling `XCUIElement.click()` directly scrolls the
    /// nested detail viewport unnecessarily and loses the click position.
    @MainActor func revealFixtureToken(timeout: TimeInterval) throws -> XCUIElement {
        let show = buttons["Show the value"].firstMatch
        guard show.waitForExistence(timeout: timeout) else { throw FixtureFailure.missingButton }
        try requireMask("not-a-real-token-synthetic")
        let window = mainWindow
        let visible = window.frame.intersection(show.frame)
        guard !visible.isEmpty else { throw FixtureFailure.outsideWindow }
        let origin = window.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx: visible.midX - window.frame.minX, dy: visible.midY - window.frame.minY)).click()
        return show
    }

    private enum FixtureFailure: Error { case missingButton, outsideWindow }

    /// Wide and narrow windows use the same system pop-up button.
    @MainActor var toolMenu: XCUIElement { toolbars.popUpButtons.firstMatch }

    /// The menu bar icon. Searches only the target process's status items by stable ID or name in the current system
    /// language.
    @MainActor var statusIcon: XCUIElement {
        let label = NSPredicate(format: "identifier == 'layerglass:status' OR label IN {'Layerglass','层镜'} OR title IN {'Layerglass','层镜'}")
        let item = statusItems.matching(label).firstMatch
        if item.exists { return item }
        return menuBarItems.matching(identifier: "layerglass:status").firstMatch
    }

    /// Waits for the first tool list to be published before opening the menu.
    @MainActor func selectTool(_ name: String) {
        guard toolMenu.waitForExistence(timeout: 15) else {
            XCTFail("Tool menu missing")
            return
        }
        toolMenu.click()
        // The window title is also the tool name, so the Window menu contains an item with the same name.
        let item = menuItems.matching(NSPredicate(format: "identifier BEGINSWITH 'tool:' AND title == %@", name)).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 5), name)
        if item.exists { item.click() }
    }

    /// The system can expose the file picker as a sheet or a dialog. Each query checks both roles for the confirmation
    /// button to avoid guessing the role before the panel appears or matching a button with the same name in the Touch
    /// Bar.
    @MainActor func folderConfirmation(timeout: TimeInterval) throws -> XCUIElement {
        let button = descendants(matching: .any)
            .matching(
                NSPredicate(
                    format: "elementType == %d OR elementType == %d",
                    XCUIElement.ElementType.sheet.rawValue, XCUIElement.ElementType.dialog.rawValue)
            )
            .buttons.matching(identifier: "OKButton").firstMatch
        guard button.waitForExistence(timeout: timeout) else { throw FolderPanelFailure.unavailable }
        return button
    }

    /// Prevents typing a path into another window that may still be in front when the folder picker is missing.
    private enum FolderPanelFailure: Error { case unavailable }

    /// Identifies the main window by the ever-present Settings button, even when the sidebar is collapsed.
    @MainActor var mainWindow: XCUIElement {
        windows.containing(.button, identifier: "settings:open").firstMatch
    }
}

extension XCUIElement {
    /// Downscales the element screenshot, converts it to grayscale, and averages the pixels to distinguish light and
    /// dark appearances. Returns a value from 0 for black to 1 for white.
    @MainActor var brightness: Double {
        let side = 32
        var pixels = [UInt8](repeating: 0, count: side * side)
        guard let image = screenshot().image.cgImage(forProposedRect: nil, context: nil, hints: nil),
            let context = CGContext(
                data: &pixels, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side,
                space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)
        else { return 1 }
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        return Double(pixels.reduce(0) { $0 + Int($1) }) / Double(side * side * 255)
    }
}

enum TestEnvironment {
    /// A minimal two-tool sample. Paths are generated for each run, so there's no need to check out an additional
    /// configuration tree.
    static func makeHome() throws -> URL {
        let root = URL(fileURLWithPath: "/private/tmp", isDirectory: true)
            .appendingPathComponent("layerglass-ui-\(UUID().uuidString)")
        let home = root.appendingPathComponent("home")
        let files = FileManager.default
        try files.createDirectory(at: root, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        let samples = [
            ".claude.json":
                "{\n  \"mcpServers\": {\n    \"notes\": { \"type\": \"stdio\", \"command\": \"node\", \"args\": [\"~/mcp/notes.mjs\"] },\n    \"linear\": { \"type\": \"http\", \"url\": \"https://mcp.linear.example/mcp\" }\n  },\n  \"projects\": {\n    \"{{HOME}}/work/app\": { \"hasTrustDialogAccepted\": true, \"lastSessionId\": \"fake-session\" }\n  }\n}\n",
            ".claude/CLAUDE.md":
                "# Sample workspace\n\nThe home folder Layerglass's UI tests read instead of this Mac.\n\n@~/.claude/policy.md\n",
            ".claude/agents/reviewer.md":
                "---\nname: reviewer\ndescription: Reviews a change before it is committed.\nskills: deploy\n---\n\nRead the diff and point out what breaks.\n",
            ".claude/commands/release-notes.md":
                "---\ndescription: Write release notes from the last commits.\n---\n\nRead the git log since the last tag and group it.\n",
            ".claude/hooks/notify.sh": "#!/bin/sh\necho \"session started\"\n",
            ".claude/keybindings.json":
                "{\n  \"bindings\": [{ \"context\": \"Chat\", \"bindings\": { \"ctrl+s\": \"chat:submit\" } }]\n}\n",
            ".claude/output-styles/concise.md":
                "---\nname: concise\ndescription: Short answers, no preamble.\n---\n\nAnswer in as few words as the question allows.\n",
            ".claude/policy.md": "# Working agreement\n\nSmall commits, tests first.\n",
            ".claude/rules/rust.md": "---\npaths:\n  - \"**/*.rs\"\n---\n\n# Rust\n\nRun cargo fmt before committing.\n",
            ".claude/settings.json":
                "{\n  \"model\": \"opus\",\n  \"outputStyle\": \"concise\",\n  \"env\": {\n    \"ANTHROPIC_BASE_URL\": \"https://gateway.example.test\",\n    \"GITHUB_TOKEN\": \"not-a-real-token-synthetic\"\n  },\n  \"permissions\": { \"allow\": [\"Bash(cargo test:*)\"], \"deny\": [\"Read(./.env)\"] },\n  \"hooks\": {\n    \"SessionStart\": [{ \"hooks\": [{ \"type\": \"command\", \"command\": \"~/.claude/hooks/notify.sh\" }] }],\n    \"PreToolUse\": [{ \"matcher\": \"Bash\", \"hooks\": [{ \"type\": \"command\", \"command\": \"jq -r .tool_input.command\" }] }]\n  }\n}\n",
            ".claude/skills/deploy/SKILL.md":
                "---\nname: deploy\ndescription: Ship the app to the test server.\ndisable-model-invocation: true\n---\n\n# Deploy\n\nRun [the script](scripts/ship.sh) with the version.\n",
            ".claude/skills/deploy/scripts/ship.sh": "#!/bin/sh\necho \"shipping $1\"\n",
            ".claude/themes/paper.json": "{ \"name\": \"Paper\", \"base\": \"light\", \"overrides\": { \"claude\": \"#c96442\" } }\n",
            ".claude/workflows/review.js":
                "export const meta = {\n  name: \"review\",\n  description: \"Review the changed files\",\n  phases: [{ title: \"Read\" }, { title: \"Report\" }],\n};\n",
            ".codex/AGENTS.md": "# Codex habits\n\nKeep diffs small.\n",
            ".codex/config.toml":
                "model = \"gpt-5.5\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-mcp\"]\n\n[projects.\"{{HOME}}/work/app\"]\ntrust_level = \"trusted\"\n",
            ".codex/rules/default.rules":
                "prefix_rule(pattern = [\"git\", \"status\"], decision = \"allow\")\nprefix_rule(pattern = [\"git\", \"push\"], decision = \"prompt\", justification = \"Pushing is shared\")\n",
            "mcp/notes.mjs": "// A fake MCP server: the sample workspace's notes server runs this file.\nconsole.log(\"notes\");\n",
            "work/app/.claude/settings.local.json": "{ \"model\": \"sonnet\" }\n",
            "work/app/CLAUDE.md": "# App\n\nA project in the sample workspace.\n",
        ]
        do {
            for (path, text) in samples {
                let file = home.appendingPathComponent(path)
                try files.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
                try text.replacingOccurrences(of: "{{HOME}}", with: home.path)
                    .write(to: file, atomically: true, encoding: .utf8)
            }
            return home
        } catch {
            try? files.removeItem(at: root)
            throw error
        }
    }

    /// Prepares the app for launch in the specified language with an isolated temporary directory as HOME. Ignores
    /// saved window state and removes the copy after the test case.
    @MainActor
    static func app(for test: XCTestCase, language: String = "en") throws -> XCUIApplication {
        try checkMotion()
        let app = XCUIApplication()
        let home = try makeHome()
        let folder = home.deletingLastPathComponent()
        test.addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        app.launchEnvironment["HOME"] = home.path
        app.launchEnvironment["CFFIXED_USER_HOME"] = home.path
        app.launchArguments += [
            "-ApplePersistenceIgnoreState", "YES",
            "-AppleLanguages", "(\(language))",
        ]
        if let screen = NSScreen.main {
            app.launchArguments += ["-NSWindow Frame main", testWindowFrame(on: screen)]
        }
        return app
    }

    private struct WrongMotion: Error { let reduced: Bool }

    /// When the runner specifies whether Reduce Motion should be on or off, checks the actual system setting. Stops if
    /// it hasn't taken effect so the run can't count as testing that state.
    @MainActor private static func checkMotion() throws {
        guard let wanted = ProcessInfo.processInfo.environment["LAYERGLASS_REDUCE_MOTION"] else { return }
        let reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard String(reduced) == wanted else { throw WrongMotion(reduced: reduced) }
    }

    /// Opens a sufficiently wide window on each launch so tests that shrink the window don't affect later cases.
    @MainActor private static func testWindowFrame(on screen: NSScreen) -> String {
        let visible = screen.visibleFrame
        let full = screen.frame
        let width = min(1280, visible.width)
        let height = min(800, visible.height)
        return [
            visible.midX - width / 2, visible.midY - height / 2, width, height,
            full.minX, full.minY, full.width, full.height,
        ].map { String(Int($0)) }.joined(separator: " ")
    }

    /// Overrides the window size set by `TestEnvironment.app`. Must be called before launch.
    @MainActor
    static func setWindow(width: Int, height: Int, for app: XCUIApplication) throws {
        let place = try XCTUnwrap(app.launchArguments.firstIndex(of: "-NSWindow Frame main")) + 1
        var parts = app.launchArguments[place].components(separatedBy: " ")
        (parts[2], parts[3]) = (String(width), String(height))
        app.launchArguments[place] = parts.joined(separator: " ")
    }

    /// Returns the temporary home folder `TestEnvironment.app` set for this test app.
    @MainActor
    static func home(of app: XCUIApplication) throws -> URL {
        let home = try XCTUnwrap(app.launchEnvironment["HOME"], "the app was made by TestEnvironment.app")
        return URL(fileURLWithPath: home, isDirectory: true)
    }

    /// Restricts writes to the test case's own isolated directory. Checks existing entries and creates missing
    /// directories one level at a time. Never compares /tmp and /private/tmp as strings or follows symbolic links in
    /// intermediate or final components.
    @MainActor
    private static func fixture(_ relative: String, in home: URL) throws -> URL {
        let parts = relative.split(separator: "/", omittingEmptySubsequences: false)
        guard home.lastPathComponent == "home",
            home.deletingLastPathComponent().lastPathComponent.hasPrefix("layerglass-ui-"),
            !parts.isEmpty, !parts.contains(where: { $0.isEmpty || $0 == "." || $0 == ".." })
        else { throw CocoaError(.fileWriteNoPermission) }
        let files = FileManager.default
        var path = home
        for (index, part) in parts.enumerated() {
            path.appendPathComponent(String(part))
            let leaf = index == parts.count - 1
            do {
                let type = try files.attributesOfItem(atPath: path.path)[.type] as? FileAttributeType
                guard type == (leaf ? .typeRegular : .typeDirectory) else {
                    throw CocoaError(.fileWriteNoPermission)
                }
            } catch let error as CocoaError where error.code == .fileReadNoSuchFile || error.code == .fileNoSuchFile {
                if !leaf { try files.createDirectory(at: path, withIntermediateDirectories: false) }
            }
        }
        return path
    }

    /// Restricts both the link and its target to the current test case. The target can be a directory.
    @MainActor
    static func link(_ rel: String, to target: String, for app: XCUIApplication) throws {
        let home = try home(of: app)
        let link = try fixture(rel, in: home)
        guard !target.hasPrefix("/"), !target.split(separator: "/").contains("..") else {
            throw CocoaError(.fileWriteNoPermission)
        }
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: home.appendingPathComponent(target))
    }

    /// Links to a program bundled with the test. Files written by the runner carry the sandbox quarantine flag, so the
    /// app can't execute them directly.
    @MainActor
    static func link(_ rel: String, toResource name: String, of test: XCTestCase, for app: XCUIApplication) throws {
        let link = try fixture(rel, in: home(of: app))
        let program = try XCTUnwrap(Bundle(for: type(of: test)).url(forResource: name, withExtension: nil))
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: program)
    }

    /// Simulates an external change in the specified app's temporary home folder.
    @MainActor
    static func write(_ text: String, to rel: String, for app: XCUIApplication) throws {
        let file = try fixture(rel, in: home(of: app))
        try text.write(to: file, atomically: true, encoding: .utf8)
    }
}

extension XCUIApplication {
    /// Filters projects in the actual toolbar and opens a project. Long lists and projects with identical names use the
    /// same entry point.
    @MainActor func chooseProjectInPicker(_ name: String, path: String? = nil) {
        let picker = buttons["scope:choose"].firstMatch
        XCTAssertTrue(picker.waitForExistence(timeout: 20))
        picker.click()
        let field = textFields["scope:filter"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.click()
        field.typeText(path ?? name)
        let row = buttons["project:\(name)"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.click()
    }

    /// The toolbar shows the project name after selection.
    @MainActor func selectProject(_ name: String, path: String? = nil) {
        chooseProjectInPicker(name, path: path)
        let chosen = NSPredicate(format: "identifier == %@ AND label CONTAINS %@", "scope:choose", name)
        XCTAssertTrue(buttons.matching(chosen).firstMatch.waitForExistence(timeout: 15))
    }
}

// Search for content only in the test process's memory. Passing a credential to XCTest as an element name puts its
// value in the action log. https://developer.apple.com/documentation/xcuiautomation/xcuielementsnapshot
extension XCUIElementSnapshot {
    /// Covers readable text in system buttons, combined labels, and the body.
    var texts: [String] { [label, value as? String, title].compactMap { $0 } }

    func includes(_ text: String) -> Bool { texts.contains { $0.contains(text) } }

    /// Traverses the tree in place, checking parents first and stopping at the first match.
    func first(matching predicate: (any XCUIElementSnapshot) -> Bool) -> (any XCUIElementSnapshot)? {
        if predicate(self) { return self }
        for child in children {
            if let match = child.first(matching: predicate) { return match }
        }
        return nil
    }
}

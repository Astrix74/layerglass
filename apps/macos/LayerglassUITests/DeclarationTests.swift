// For tools whose configuration comes from files, the list must show each item's source, whether it takes effect, and
// why. The detail view must link to the other end of each relationship. Save screenshots of each screen for visual
// review.

import XCTest

final class DeclarationTests: XCTestCase {
    /// The time limit for the initial scan and for the page to appear.
    let patience: TimeInterval = 20

    /// Locates an element by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Writes a fictional OpenCode setup with skills that share a name, a linked skill, two server types, a disabled
    /// server, and imported instructions.
    @MainActor
    private func writeOpenCode(for app: XCUIApplication) throws {
        let files = [
            ".config/opencode/opencode.json": """
            {
              "model": "synthetic/large",
              "instructions": ["~/notes/style.md"],
              "mcp": {
                "docs": { "type": "local", "command": ["docs-server"] },
                "team": { "type": "remote", "url": "https://example.invalid/mcp" },
                "old": { "type": "local", "command": ["old-server"], "enabled": false }
              }
            }
            """,
            ".config/opencode/AGENTS.md": "# Habits\n\nKeep changes small.\n",
            ".config/opencode/skills/lint/SKILL.md": "---\nname: lint\ndescription: Checks the code style.\n---\nRun it.\n",
            ".agents/skills/lint/SKILL.md": "---\nname: lint\ndescription: The older copy.\n---\nRun it.\n",
            "dotfiles/review/SKILL.md": "---\nname: review\ndescription: Reads a change before it is merged.\n---\nRead it.\n",
            "notes/style.md": "# Style\n\nShort sentences.\n",
        ]
        for (path, text) in files { try TestEnvironment.write(text, to: path, for: app) }
        try TestEnvironment.link(".config/opencode/skills/review", to: "dotfiles/review", for: app)
    }

    /// Launches the app and selects OpenCode.
    @MainActor
    private func open(language: String = "en") throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: self, language: language)
        try writeOpenCode(for: app)
        app.launch()
        app.selectTool("OpenCode")
        XCTAssertTrue(element(app, "kind:skills").waitForExistence(timeout: patience))
        return app
    }

    /// An overridden skill identifies and links to the copy in use. Linked skills carry a label.
    @MainActor
    func testListsSayWhereAnEntryComesFromAndWhyItIsNotUsed() throws {
        let app = try open()
        element(app, "kind:skills").click()
        let review = element(app, "row:review")
        XCTAssertTrue(review.waitForExistence(timeout: patience))
        XCTAssertTrue(review.label.contains("Reads a change before it is merged."), review.label)
        XCTAssertTrue(review.label.contains("Link"), review.label)
        XCTAssertTrue(app.showing("~/.agents/skills").exists)
        let copies = app.descendants(matching: .any).matching(identifier: "row:lint")
        let unused = copies.matching(NSPredicate(format: "label CONTAINS %@", "Uses ~")).firstMatch
        XCTAssertTrue(unused.exists)
        XCTAssertTrue(unused.label.contains("~/.config/opencode/skills/lint/SKILL.md"), unused.label)
        keepScreenshot(app, "declarations-skills")

        unused.click()
        let other = app.links["~/.config/opencode/skills/lint/SKILL.md"].firstMatch
        XCTAssertTrue(other.waitForExistence(timeout: patience))
        // The source at the top of the detail view uses the same name as the list group.
        XCTAssertTrue(app.showing("Skills › Compatibility").exists)
        keepScreenshot(app, "declarations-overridden")
        other.click()
        XCTAssertTrue(app.links["~/.agents/skills/lint/SKILL.md"].firstMatch.waitForExistence(timeout: patience))
        keepScreenshot(app, "declarations-override")
    }

    /// When search finds two skills with the same name, each row identifies its source and the active copy is selected.
    /// Matches inside files identify the file.
    @MainActor
    func testSearchTellsCopiesOfTheSameNameApart() throws {
        let app = try open()
        app.typeKey("k", modifierFlags: .command)
        XCTAssertTrue(element(app, "search:field").waitForExistence(timeout: patience))
        app.typeText("lint")
        for source in ["Skills · Personal", "Skills · Compatibility"] {
            let row = app.buttons.matching(
                NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", "lint", source))
            XCTAssertTrue(row.firstMatch.waitForExistence(timeout: patience), source)
        }
        let chosen = app.buttons.matching(NSPredicate(format: "selected == true AND label CONTAINS %@", "lint")).firstMatch
        XCTAssertTrue(chosen.label.contains("Skills · Personal"), chosen.label)
        for path in ["~/.agents/skills/lint/SKILL.md", "~/.config/opencode/skills/lint/SKILL.md"] {
            let line = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "\(path) · line 2")).firstMatch
            XCTAssertTrue(line.waitForExistence(timeout: patience), path)
        }
        keepScreenshot(app, "declarations-search")
    }

    /// Servers show their command or address and whether they're enabled. Settings are grouped by topic and show
    /// descriptions and values. Imported instructions name the file that imports them.
    @MainActor
    func testServersSettingsAndImportsExplainThemselves() throws {
        let app = try open()
        element(app, "kind:mcp").click()
        let docs = element(app, "row:docs")
        XCTAssertTrue(docs.waitForExistence(timeout: patience))
        XCTAssertTrue(docs.label.contains("docs-server"), docs.label)
        XCTAssertTrue(docs.label.contains("Local process"), docs.label)
        let team = element(app, "row:team")
        XCTAssertTrue(team.label.contains("https://example.invalid/mcp"), team.label)
        XCTAssertTrue(team.label.contains("Remote"), team.label)
        let old = element(app, "row:old")
        XCTAssertTrue(old.label.contains("Turned off where it is written"), old.label)
        keepScreenshot(app, "declarations-servers")

        element(app, "kind:settings").click()
        let model = element(app, "row:model")
        XCTAssertTrue(model.waitForExistence(timeout: patience))
        XCTAssertTrue(model.label.contains("synthetic/large"), model.label)
        XCTAssertTrue(app.staticTexts["Models and providers"].firstMatch.exists)
        keepScreenshot(app, "declarations-settings")

        element(app, "kind:codexInstructions").click()
        let style = element(app, "row:style.md")
        XCTAssertTrue(style.waitForExistence(timeout: patience))
        XCTAssertTrue(style.label.contains("Imported"), style.label)
        style.click()
        XCTAssertTrue(app.links["~/.config/opencode/opencode.json"].firstMatch.waitForExistence(timeout: patience))
        keepScreenshot(app, "declarations-imported")
    }

    /// VoiceOver can read the description at the end of the source line that declares a server. Pressing it opens that
    /// server.
    @MainActor
    func testALineInTheFileOpensTheServerWrittenThere() throws {
        let app = try open()
        element(app, "kind:allFiles").click()
        let file = element(app, "file:opencode.json")
        XCTAssertTrue(file.waitForExistence(timeout: patience))
        file.click()
        let notes = app.textViews.firstMatch.buttons.matching(NSPredicate(format: "label == %@", "MCP servers"))
        let team = notes.element(boundBy: 1)
        XCTAssertTrue(team.waitForExistence(timeout: patience))
        XCTAssertEqual(notes.count, 3)
        keepScreenshot(app, "declarations-file-notes")
        team.click()
        XCTAssertTrue(app.staticTexts["team"].firstMatch.waitForExistence(timeout: patience))
        keepScreenshot(app, "declarations-from-file")
    }

    /// A malformed JSON5 file's body stays hidden. The settings page gives the error line number only once, the detail
    /// view explains why the body is hidden, and no secrets appear on the page.
    @MainActor
    func testABrokenJSON5FileSaysWhereItBreaksAndWhyItsTextIsHidden() throws {
        let app = try TestEnvironment.app(for: self, language: "en")
        try TestEnvironment.write(
            "{\n  gateway: { auth: { token: \"synthetic-token\" } }\n  logging: { level: \"info\" },\n}\n",
            to: ".openclaw/openclaw.json", for: app)
        app.launch()
        app.selectTool("OpenClaw")
        element(app, "kind:settings").click()
        XCTAssertTrue(app.showing("Line 3: A comma or } should come first").waitForExistence(timeout: patience))
        XCTAssertEqual(app.buttons.matching(identifier: "diagnostic:source").count, 1)
        XCTAssertTrue(app.showing("The file has an error and can't be parsed").exists)
        keepScreenshot(app, "json5-settings")
        element(app, "kind:allFiles").click()
        let file = element(app, "file:openclaw.json")
        XCTAssertTrue(file.waitForExistence(timeout: patience))
        XCTAssertTrue(file.label.contains("Contents hidden"), file.label)
        file.click()
        XCTAssertTrue(app.showing("The contents stay hidden until the format is fixed").waitForExistence(timeout: patience))
        try app.requireMask("synthetic-token")
        keepScreenshot(app, "json5-file")
    }

    /// OpenClaw agents have their own settings files. The settings page shows that the workspace value overrides the
    /// personal one. Opening the item reveals both values.
    @MainActor
    func testOpenClawAgentSettingsSayWhichFileWins() throws {
        let app = try TestEnvironment.app(for: self, language: "en")
        let files = [
            ".openclaw/openclaw.json": "{ gateway: { mode: \"local\" } }\n",
            ".openclaw/agents/main/agent/settings.json": """
            { "steeringMode": "all", "retry": { "provider": { "timeoutMs": 60000 } }, "theme": "dark" }
            """,
            ".openclaw/workspace/.openclaw/settings.json": #"{ "steeringMode": "one-at-a-time" }"#,
        ]
        for (path, text) in files { try TestEnvironment.write(text, to: path, for: app) }
        app.launch()
        app.selectTool("OpenClaw")
        element(app, "kind:settings").click()
        let modes = app.descendants(matching: .any).matching(identifier: "row:steeringMode")
        XCTAssertTrue(modes.firstMatch.waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "row:retry.provider.timeoutMs").exists)
        keepScreenshot(app, "openclaw-agent-settings")
        let personal = modes.matching(NSPredicate(format: "label CONTAINS %@", "Overridden")).firstMatch
        XCTAssertTrue(personal.exists)
        personal.click()
        XCTAssertTrue(app.showing("one-at-a-time").waitForExistence(timeout: patience))
        keepScreenshot(app, "openclaw-agent-setting")
    }

    /// Supported kinds appear even when empty and indicate which file or key to use.
    @MainActor
    func testEmptyKindsSayWhereToWrite() throws {
        let app = try open()
        element(app, "kind:subagents").click()
        XCTAssertTrue(app.showing("~/.config/opencode/agents/<name>.md").waitForExistence(timeout: patience))
        keepScreenshot(app, "declarations-empty")
        app.selectTool("Codex")
        XCTAssertTrue(element(app, "kind:codexSkills").waitForExistence(timeout: patience))
    }

    /// When there are no tools, Configuration lists the tools and directories it checked and offers a way to add a
    /// folder. All three Improve pages explain why they're empty.
    @MainActor
    func testNoToolsListsWhatWasChecked() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        let home = try TestEnvironment.home(of: app)
        for path in [".claude", ".claude.json", ".codex"] {
            try FileManager.default.removeItem(at: home.appendingPathComponent(path))
        }
        app.launch()
        XCTAssertTrue(app.showing("~/.kimi-code").waitForExistence(timeout: patience))
        XCTAssertTrue(app.showing("~/.gemini/antigravity-cli").exists)
        XCTAssertTrue(app.buttons["setup:add"].firstMatch.exists)
        keepScreenshot(app, "zh-no-tools")
        element(app, "module:improve").click()
        for page in ["sessions", "suggestions", "results"] {
            element(app, "improve:\(page)").click()
            XCTAssertTrue(app.showing("未发现工具").waitForExistence(timeout: patience), page)
            XCTAssertFalse(element(app, "sessions:auto").exists)
        }
        keepScreenshot(app, "zh-no-tools-improve")
    }

    /// Checks the translations and layout of the same pages in Simplified Chinese.
    @MainActor
    func testTheSamePagesInChinese() throws {
        let app = try open(language: "zh-Hans")
        for kind in ["skills", "mcp", "settings", "codexInstructions"] {
            element(app, "kind:\(kind)").click()
            XCTAssertTrue(
                app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'row:'"))
                    .firstMatch.waitForExistence(timeout: patience))
            keepScreenshot(app, "zh-declarations-\(kind)")
        }
        element(app, "kind:skills").click()
        let unused = app.descendants(matching: .any).matching(identifier: "row:lint")
            .matching(NSPredicate(format: "label CONTAINS %@", "已被覆盖")).firstMatch
        XCTAssertTrue(unused.waitForExistence(timeout: patience))
        unused.click()
        XCTAssertTrue(
            app.links["~/.config/opencode/skills/lint/SKILL.md"].firstMatch.waitForExistence(timeout: patience))
        // The detail view and sidebar use the same name for the kind.
        XCTAssertTrue(app.showing("兼容来源 · Skills").exists)
        keepScreenshot(app, "zh-declarations-overridden")
    }
}

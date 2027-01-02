// Checks how kinds and items are grouped on the tool page, how credentials are masked, and where empty kinds suggest
// placing files. Saves each screen for visual review.

import XCTest

final class ToolPageTests: XCTestCase {
    /// The time limit for the initial scan to finish.
    let patience: TimeInterval = 20

    /// Locates an element by accessibility ID.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Finds an element whose label or value contains the specified text to cover the entire merged row.
    @MainActor
    private func shows(_ app: XCUIApplication, _ text: String) -> Bool {
        app.showing(text).exists
    }

    @MainActor
    func testKindsAreListedUnderTheToolAndEachShowsItsItems() throws {
        let app = try TestEnvironment.app(for: self)
        let settingsFile = try TestEnvironment.home(of: app).appendingPathComponent(".claude/settings.json")
        var settings = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: settingsFile)) as? [String: Any])
        var hooks = try XCTUnwrap(settings["hooks"] as? [String: Any])
        // Claude Code ignores matchers for TaskCreated events. The interface must still show the declaration as written
        // in the file.
        hooks["TaskCreated"] = [["matcher": "Bash", "hooks": [["type": "command", "command": "echo task-created"]]]]
        settings["hooks"] = hooks
        try JSONSerialization.data(withJSONObject: settings, options: [.sortedKeys]).write(to: settingsFile)
        app.launch()
        // Open the instructions kind directly from the sidebar on Overview.
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        let top = element(app, "row:CLAUDE.md")
        XCTAssertTrue(top.exists)
        // An imported file immediately follows the file that references it and precedes subsequent rules.
        let imported = element(app, "row:policy.md")
        let rule = element(app, "row:rust.md")
        XCTAssertTrue(imported.exists)
        XCTAssertGreaterThan(imported.frame.minY, top.frame.minY)
        XCTAssertLessThan(imported.frame.minY, rule.frame.minY)
        // The rule row shows the paths it applies to.
        XCTAssertTrue(rule.label.contains("**/*.rs"))
        keepScreenshot(app, "claude-md")

        element(app, "kind:skills").click()
        XCTAssertTrue(element(app, "row:deploy").waitForExistence(timeout: patience))
        // Legacy commands have their own group.
        XCTAssertTrue(element(app, "row:release-notes").exists)
        XCTAssertTrue(app.staticTexts["Commands (older form)"].exists)
        keepScreenshot(app, "skills")

        element(app, "kind:hooks").click()
        XCTAssertTrue(app.staticTexts["SessionStart"].waitForExistence(timeout: patience))
        XCTAssertTrue(app.staticTexts["PreToolUse"].exists)
        XCTAssertTrue(app.staticTexts["Before a tool is used"].exists)
        let configured = element(app, "row:echo task-created")
        XCTAssertTrue(configured.exists)
        XCTAssertTrue(configured.label.contains("Configured matcher Bash"))
        keepScreenshot(app, "hooks")
        let docs = app.buttons["kind:about"]
        XCTAssertFalse(app.showing("hooks that match an event").exists)
        docs.click()
        XCTAssertTrue(app.showing("hooks that match an event").waitForExistence(timeout: patience))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(isSoon { !app.showing("hooks that match an event").exists })

        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        // Use a known configuration value to confirm that the original text can be found in the row.
        XCTAssertTrue(shows(app, "concise"))
        XCTAssertTrue(element(app, "row:outputStyle").label.contains("concise"))
        // Traverse the complete snapshot of the same window to check that no control exposes the original value.
        try app.requireMask("not-a-real-token-synthetic")
        keepScreenshot(app, "settings")
    }

    @MainActor
    func testASkillHookShowsWhenItRegistersAndOpensItsDefinition() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        try TestEnvironment.write(
            """
            ---
            name: acceptance-check
            description: A synthetic Skill for the Hooks walkthrough.
            hooks:
              PreToolUse:
                - hooks:
                    - type: command
                      command: echo acceptance-hook
            ---
            """, to: ".claude/skills/acceptance-check/SKILL.md", for: app)
        app.launch()
        let hooks = element(app, "kind:hooks")
        XCTAssertTrue(hooks.waitForExistence(timeout: patience))
        hooks.click()
        XCTAssertTrue(app.staticTexts["PreToolUse"].waitForExistence(timeout: patience))
        let row = element(app, "row:echo acceptance-hook")
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        XCTAssertTrue(row.label.contains("调用 Skill acceptance-check 后"))
        keepScreenshot(app, "conditional-hook-list")

        row.click()
        let skill = app.buttons["调用 Skill acceptance-check 后"].firstMatch
        XCTAssertTrue(skill.waitForExistence(timeout: patience))
        let source = app.links["SKILL.md 第 7–8 行"]
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        keepScreenshot(app, "conditional-hook-detail")
        source.click()
        let marked = element(app, "file:marked")
        XCTAssertTrue(marked.waitForExistence(timeout: patience))
        XCTAssertTrue(isSoon { app.mainWindow.frame.contains(marked.frame) })
        keepScreenshot(app, "conditional-hook-source")
    }

    @MainActor
    func testAnEmptyKindSaysWhereThingsWouldComeFrom() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:codeIntelligence").waitForExistence(timeout: patience))
        element(app, "kind:codeIntelligence").click()
        XCTAssertTrue(
            app.staticTexts["It comes only with plugins: turn on a plugin with a language server and it shows here"]
                .waitForExistence(timeout: patience))
        keepScreenshot(app, "empty-kind")
    }

    @MainActor
    func testAllFilesListsEveryFileByFolderAndOpensOne() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:allFiles").waitForExistence(timeout: patience))
        element(app, "kind:allFiles").click()
        XCTAssertTrue(element(app, "file:settings.json").waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "file:ship.sh").exists)
        element(app, "file:settings.json").click()
        XCTAssertTrue(app.showing("\"outputStyle\"").waitForExistence(timeout: patience))
        keepScreenshot(app, "all-files")
    }

    @MainActor
    func testOverviewFollowsTheSelectedTool() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(element(app, "kind:claudeMd").waitForExistence(timeout: patience))
        element(app, "kind:claudeMd").click()
        app.outlines.staticTexts["Overview"].click()
        XCTAssertTrue(element(app, "overview:claudeCode").waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "overview:codex").exists)
        app.selectTool("Codex")
        XCTAssertTrue(element(app, "overview:codex").waitForExistence(timeout: patience))
        XCTAssertFalse(element(app, "overview:claudeCode").exists)
        keepScreenshot(app, "overview")
    }

    /// Switching to Codex from a kind unique to Claude uses the same page and navigation history as opening Overview
    /// directly.
    @MainActor
    func testSwitchingAnUnmatchedCategoryOpensTheRealOverview() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let intelligence = element(app, "kind:codeIntelligence")
        XCTAssertTrue(intelligence.waitForExistence(timeout: patience))
        intelligence.click()
        XCTAssertTrue(element(app, "setup:menu").waitForExistence(timeout: patience))
        app.selectTool("Codex")
        let overview = element(app, "overview:codex")
        XCTAssertTrue(overview.waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "overview:health:codex").waitForExistence(timeout: patience))
        app.typeKey("[", modifierFlags: .command)
        XCTAssertTrue(element(app, "setup:menu").waitForExistence(timeout: patience))
        XCTAssertTrue(intelligence.exists)
        app.typeKey("]", modifierFlags: .command)
        XCTAssertTrue(overview.waitForExistence(timeout: patience))
    }

    /// For values Codex can't read, both the settings page and the source text show the line number, the expected
    /// value, and the effect on the entire configuration.
    @MainActor
    func testAValueCodexCannotReadSaysWhatBelongsThere() throws {
        for language in ["en", "zh-Hans"] {
            let app = try TestEnvironment.app(for: self, language: language)
            let config = """
                model = "gpt-5.5"
                model_verbosity = 5
                hide_agent_reasoning = "yes"
                features.multi_agent_v2 = 1
                tui.notifications = 3

                [mcp_servers.docs]
                command = "docs"
                args = "serve"
                """
            try TestEnvironment.write(config, to: ".codex/config.toml", for: app)
            app.launch()
            app.selectTool("Codex")
            keepScreenshot(app, "\(language)-codex-overview")
            element(app, "kind:codexConfig").click()
            let words = language == "en" ? "model_verbosity should be low, medium, or high" : "model_verbosity 应该写：low"
            XCTAssertTrue(app.showing(words).waitForExistence(timeout: patience))
            keepScreenshot(app, "\(language)-codex-values")
            element(app, "row:model_verbosity").click()
            XCTAssertTrue(app.buttons["diagnostic:source"].firstMatch.waitForExistence(timeout: patience))
            keepScreenshot(app, "\(language)-codex-value")
            // An invalid server declaration affects the entire configuration. The explanation appears on the server's
            // own row.
            element(app, "kind:codexMcp").click()
            element(app, "row:docs").click()
            let impact = language == "en" ? "the command line does not start" : "命令行无法启动"
            XCTAssertTrue(app.showing(impact).waitForExistence(timeout: patience))
            XCTAssertTrue(app.showing(language == "en" ? "args should be a list" : "args 应该写：列表").exists)
            keepScreenshot(app, "\(language)-codex-server")
            app.terminate()
        }
    }

    @MainActor
    func testCodexHasItsOwnKinds() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            #"{"hooks":{"SessionStart":[{"matcher":"startup","hooks":[{"type":"command","command":"sh ~/.codex/hooks/not-there.sh"}]}]}}"#,
            to: ".codex/hooks.json", for: app)
        app.launch()
        app.selectTool("Codex")
        XCTAssertTrue(element(app, "kind:codexInstructions").waitForExistence(timeout: patience))
        element(app, "kind:codexInstructions").click()
        XCTAssertTrue(element(app, "row:AGENTS.md").waitForExistence(timeout: patience))
        element(app, "kind:codexRules").click()
        XCTAssertTrue(element(app, "row:default.rules").waitForExistence(timeout: patience))
        keepScreenshot(app, "codex-rules")
        element(app, "kind:codexHooks").click()
        let hook = element(app, "row:not-there.sh")
        XCTAssertTrue(hook.waitForExistence(timeout: patience))
        XCTAssertTrue(hook.label.contains("Configured matcher startup"))
        XCTAssertTrue(hook.label.contains("Personal settings"))
        XCTAssertTrue(hook.label.contains("File not found"))
        keepScreenshot(app, "codex-hooks")
        element(app, "kind:codexConfig").click()
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        XCTAssertTrue(element(app, "row:projects").label.contains("Whether the project is trusted"))
        keepScreenshot(app, "codex-config")
    }
}

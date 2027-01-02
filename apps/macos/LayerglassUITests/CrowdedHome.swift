// Extends the base fixture for complex window regression tests with a deeply nested shared skill, projects with
// identical names, a plugin manifest with nested values, and a Codex MCP server with several long variables.

import XCTest

enum CrowdedHome {
    /// The last line of the shared skill's body links to a file in its directory. The link lies beyond the first
    /// screenful of the detail view.
    static let lastLine = "[selectors](references/selectors.md)"

    /// Fourteen files in addition to SKILL.md, nested up to four levels deep.
    private static let skillFiles = [
        "agents/openai.yaml",
        "learnings/github/browser-tools/repo-stats.js",
        "learnings/github/notes/overview.md",
        "learnings/github/tools/open-issues.js",
        "learnings/github/tools/search-repos.js",
        "learnings/github/manifest.json",
        "learnings/google/browser-tools/autocomplete.js",
        "learnings/google/notes/overview.md",
        "learnings/google/tools/search-extract.js",
        "learnings/google/manifest.json",
        "learnings/x-com/browser-tools/extract-post.js",
        "references/selectors.md",
        "scripts/open.sh",
        "scripts/snapshot.sh",
    ]

    /// A description long enough to exceed the default line limit in the detail view.
    private static let longDescription =
        "When you need a browser, read this skill by default. Use it to open and operate websites, fill forms, "
        + "click buttons, take screenshots, extract page data, sign in, and perform other browser automation "
        + "tasks, as well as web app testing, dogfooding, QA, bug investigation, and app-quality review. Agents "
        + "can use the logged-in websites and personal context to complete tasks and collaborate smoothly "
        + "through the browser interface. Therefore, prefer it over built-in browsers or other web tools."

    /// Creates an app with the extended fixture without launching it.
    @MainActor
    static func app(for test: XCTestCase, language: String = "en") throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: test, language: language)
        let home = try TestEnvironment.home(of: app).path
        // Both tools link to the same directory outside their own folders. A link to a file in that directory appears
        // at the end of a long body so the user must scroll to select it.
        let steps = (1...60).map { "Step \($0): open the page and read it." }.joined(separator: "\n")
        try TestEnvironment.write(
            "---\nname: browser\ndescription: \(longDescription)\n---\n\n# browser\n\n\(steps)\n\n\(lastLine)\n",
            to: "tools/browser/SKILL.md", for: app)
        for file in skillFiles {
            try TestEnvironment.write("fake \(file)\n", to: "tools/browser/\(file)", for: app)
        }
        try TestEnvironment.link(".claude/skills/browser", to: "tools/browser", for: app)
        try TestEnvironment.link(".agents/skills/browser", to: "tools/browser", for: app)
        for name in ["docs", "lint", "release", "review", "triage"] {
            try TestEnvironment.write(
                "---\nname: \(name)\ndescription: A fake skill named \(name).\n---\n\n# \(name)\n",
                to: ".claude/skills/\(name)/SKILL.md", for: app)
        }
        // Add a second project whose last directory component is app.
        try TestEnvironment.write("# The other app\n", to: "side/app/CLAUDE.md", for: app)
        try TestEnvironment.write(
            """
            {
              "projects": {
                "\(home)/work/app": { "hasTrustDialogAccepted": true, "lastSessionId": "fake-session" },
                "\(home)/side/app": { "hasTrustDialogAccepted": true, "lastSessionId": "fake-session-2" }
              }
            }

            """, to: ".claude.json", for: app)
        // The plugin manifest contains nested values and the plugin also provides a skill.
        let plugin = ".claude/plugins/cache/fake-market/typescript-lsp/1.0.0"
        try TestEnvironment.write(
            """
            {
              "name": "typescript-lsp",
              "description": "TypeScript and JavaScript language server for code intelligence",
              "version": "1.0.0",
              "author": { "name": "Fake Author", "email": "author@sample.test" },
              "category": "development"
            }

            """, to: "\(plugin)/.claude-plugin/plugin.json", for: app)
        try TestEnvironment.write("# typescript-lsp\n", to: "\(plugin)/README.md", for: app)
        try TestEnvironment.write(
            "---\nname: tsc\ndescription: Type-check the project.\n---\n\n# tsc\n",
            to: "\(plugin)/skills/tsc/SKILL.md", for: app)
        try TestEnvironment.write(
            """
            { "version": 2, "plugins": { "typescript-lsp@fake-market": [
              { "scope": "user", "installPath": "\(home)/\(plugin)", "version": "1.0.0" }
            ] } }

            """, to: ".claude/plugins/installed_plugins.json", for: app)
        // Enable the plugin in shared settings.
        try TestEnvironment.write(
            """
            {
              "model": "opus",
              "outputStyle": "concise",
              "env": {
                "ANTHROPIC_BASE_URL": "https://gateway.example.test",
                "GITHUB_TOKEN": "not-a-real-token-synthetic"
              },
              "enabledPlugins": { "typescript-lsp@fake-market": true }
            }

            """, to: ".claude/settings.json", for: app)
        // Add a Codex MCP server with several long variables, including a test token.
        try TestEnvironment.write(
            """
            model = "gpt-5.5"

            [mcp_servers.node_repl]
            command = "/Applications/Fake.app/Contents/Resources/node/bin/node"
            args = ["repl.js"]

            [mcp_servers.node_repl.env]
            NODE_REPL_NATIVE_PIPE_CONNECT_TIMEOUT_MS = "1000"
            NODE_REPL_NODE_MODULE_DIRS = "/Applications/Fake.app/Contents/Resources/node/lib/node_modules"
            NODE_REPL_TRUSTED_CODE_PATHS = "\(home)/.codex:/Applications/Fake.app/Contents/Resources/node/lib/node_modules"
            CODEX_HOME = "\(home)/.codex"
            BROWSER_USE_API_TOKEN = "not-a-real-token-crowded-home"
            BROWSER_USE_TINYSKY_ENABLED = "1"

            [projects."\(home)/work/app"]
            trust_level = "trusted"

            """, to: ".codex/config.toml", for: app)
        return app
    }
}

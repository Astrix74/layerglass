// Each of the five tools whose configuration comes from files has a fictional setup with every kind populated, a local
// server, a remote server, and a fake secret. The four tools that read project configuration also have files in
// work/app, a project recorded by Claude Code and Codex.

import XCTest

/// One tool's home folder and an expected row for each kind.
struct ToolHome {
    /// The name in the tool menu.
    let name: String
    /// Files in the home folder and their contents. The temporary home folder replaces `{{HOME}}`.
    let files: [String: String]
    /// A sidebar kind and an item expected on its page.
    let rows: [(kind: String, name: String)]
    /// A settings key to inspect in the detail view.
    let setting: String
    /// Subheadings expected on the settings page.
    let headings: [String]
    /// The match condition declared by the hook that runs `check.sh`. Tools without such a hook leave this unset.
    var hookMatcher: String? = nil
    /// This tool's files in `work/app` and their contents.
    var project: [String: String] = [:]
    /// A kind on the project page and a project item expected under it.
    var projectRows: [(kind: String, name: String)] = []

    /// A fake secret in a server environment variable. Its unmasked value must never appear on any page.
    static let token = "not-a-real-token-synthetic"

    /// Sets up the temporary home folder and returns the app before launch.
    @MainActor
    func app(for test: XCTestCase, language: String = "en") throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: test, language: language)
        let home = try TestEnvironment.home(of: app).path
        for (path, text) in files {
            try TestEnvironment.write(text.replacingOccurrences(of: "{{HOME}}", with: home), to: path, for: app)
        }
        for (path, text) in project {
            try TestEnvironment.write(text, to: "work/app/\(path)", for: app)
        }
        return app
    }
}

extension ToolHome {
    /// A skill written the same way for all five tools. Its body links to another file in the folder.
    private static let skill = """
        ---
        name: review
        description: Reads a change before it is merged.
        ---

        Read [the checklist](references/checklist.md) first.
        """
    /// The second file in the skill folder.
    private static let checklist = "# Checklist\n\n- Tests cover the change.\n"
    /// A skill installed with a plugin.
    private static let pluginSkill = "---\nname: jot\ndescription: Writes down a decision.\n---\n\nWrite it down.\n"
    /// A subagent defined in a single file.
    private static let reviewer = "---\nname: reviewer\ndescription: Points out what a change breaks.\n---\n\nRead the diff.\n"
    /// Instructions read in every session.
    private static let habits = "# Habits\n\nKeep changes small.\n"
    /// The script the hook runs.
    private static let check = "#!/bin/sh\necho checked\n"
    /// A skill available only in the project.
    private static let release = "---\nname: release\ndescription: Tags a version and writes the notes.\n---\n\nTag it.\n"
    /// A project skill with the same name as a personal skill.
    private static let ownReview = "---\nname: review\ndescription: Checks this repository's own rules.\n---\n\nRead the rules.\n"

    static let openCode = ToolHome(
        name: "OpenCode",
        files: [
            ".config/opencode/opencode.json": """
            {
              "model": "synthetic/large",
              "default_agent": "reviewer",
              "instructions": ["~/notes/style.md"],
              "share": "disabled",
              "snapshots": true,
              "compaction": { "auto": true },
              "update": "notify",
              "server": { "port": 4096 },
              "plugins": ["opencode-notify"],
              "typo_key": true,
              "providers": {
                "team": {
                  "name": "Team gateway",
                  "options": { "baseURL": "https://gateway.example.test/v1", "apiKey": "\(token)" }
                }
              },
              "mcp": {
                "servers": {
                  "docs": {
                    "type": "local",
                    "command": ["npx", "-y", "docs-mcp"],
                    "environment": { "DOCS_TOKEN": "\(token)" },
                    "timeout": 5000
                  },
                  "team": { "type": "remote", "url": "https://example.invalid/mcp" }
                }
              }
            }
            """,
            ".config/opencode/cli.json": #"{ "theme": { "name": "light" }, "animations": true }"#,
            ".config/opencode/AGENTS.md": habits,
            ".config/opencode/skills/review/SKILL.md": skill,
            ".config/opencode/skills/review/references/checklist.md": checklist,
            ".config/opencode/agents/reviewer.md":
                "---\ndescription: Points out what a change breaks.\nmode: subagent\ntemperature: 0.1\n---\n\nRead the diff.\n",
            ".config/opencode/plugins/notify.ts": "export default async () => ({})\n",
            "notes/style.md": "# Style\n\nShort sentences.\n",
        ],
        rows: [
            ("codexInstructions", "AGENTS.md"), ("skills", "review"), ("mcp", "docs"), ("subagents", "reviewer"),
            ("plugins", "notify.ts"), ("settings", "model"),
        ],
        setting: "model", headings: ["Models and providers", "Keys not in the docs"],
        project: [
            "opencode.json": """
            {
              "model": "synthetic/small",
              "providers": { "team": { "options": { "timeout": 1000 } } },
              "typo_here": 1,
              "mcp": { "servers": { "docs": { "type": "remote", "url": "https://docs.example.invalid/mcp" } } }
            }
            """,
            ".opencode/skills/release/SKILL.md": release,
            ".opencode/skills/review/SKILL.md": ownReview,
        ],
        projectRows: [("skills", "release"), ("mcp", "docs"), ("settings", "providers.team")])

    static let kimiCode = ToolHome(
        name: "Kimi Code",
        files: [
            ".kimi-code/config.toml": """
            default_model = "team/large"
            default_permission_mode = "auto"
            telemetry = false
            typo_key = true

            [thinking]
            enabled = true

            [loop_control]
            max_steps_per_turn = 80

            [providers.team]
            type = "openai"
            base_url = "https://gateway.example.test/v1"
            api_key = "\(token)"

            [models."team/large"]
            provider = "team"
            model = "large"
            max_context_size = 200000

            [[hooks]]
            event = "PreToolUse"
            matcher = "Shell"
            command = "~/.kimi-code/hooks/check.sh"
            timeout = 10
            """,
            ".kimi-code/tui.toml": "theme = \"light\"\n",
            ".kimi-code/hooks/check.sh": check,
            ".kimi-code/mcp.json": """
            {
              "mcpServers": {
                "docs": {
                  "command": "npx",
                  "args": ["-y", "docs-mcp"],
                  "env": { "DOCS_TOKEN": "\(token)" },
                  "startupTimeoutMs": 5000
                },
                "team": { "url": "https://example.invalid/mcp" }
              }
            }
            """,
            ".kimi-code/AGENTS.md": habits,
            ".kimi-code/skills/review/SKILL.md": skill,
            ".kimi-code/skills/review/references/checklist.md": checklist,
            ".kimi-code/agents/reviewer.md": reviewer,
            ".kimi-code/plugins/installed.json":
                #"{ "plugins": [{ "id": "notes", "root": "{{HOME}}/.kimi-code/plugins/managed/notes", "enabled": true }] }"#,
            ".kimi-code/plugins/managed/notes/kimi.plugin.json":
                #"{ "name": "notes", "version": "1.0.0", "description": "Keeps notes between sessions.", "skills": "./skills" }"#,
            ".kimi-code/plugins/managed/notes/skills/jot/SKILL.md": pluginSkill,
        ],
        rows: [
            ("codexInstructions", "AGENTS.md"), ("skills", "review"), ("mcp", "docs"), ("subagents", "reviewer"),
            ("hooks", "check.sh"), ("plugins", "notes"), ("settings", "default_model"),
        ],
        setting: "default_model", headings: ["Models and providers", "Keys not in the docs"], hookMatcher: "Shell",
        project: [
            ".kimi-code/mcp.json": #"{ "mcpServers": { "docs": { "url": "https://docs.example.invalid/mcp" } } }"#,
            ".kimi-code/skills/release/SKILL.md": release,
            ".kimi-code/skills/review/SKILL.md": ownReview,
        ],
        projectRows: [("skills", "release"), ("mcp", "docs"), ("settings", "default_model")])

    static let zCode = ToolHome(
        name: "ZCode",
        files: [
            ".zcode/cli/config.json": """
            {
              "ui": { "locale": "en-US", "theme": "light" },
              "permission": { "mode": "auto" },
              "modelStream": { "idleTimeoutMs": 60000 },
              "typo_key": true,
              "mcp": {
                "servers": {
                  "docs": {
                    "type": "stdio",
                    "command": "npx",
                    "args": ["-y", "docs-mcp"],
                    "env": { "DOCS_TOKEN": "\(token)" },
                    "timeout": 5000
                  },
                  "team": { "type": "http", "url": "https://example.invalid/mcp" }
                }
              },
              "hooks": {
                "enabled": true,
                "events": {
                  "PreToolUse": [
                    {
                      "matcher": "Bash",
                      "hooks": [{ "type": "command", "command": "~/.zcode/hooks/check.sh", "timeoutMs": 10000 }]
                    }
                  ]
                }
              },
              "plugins": { "dirs": ["{{HOME}}/tools/notes"] }
            }
            """,
            ".zcode/hooks/check.sh": check,
            ".zcode/AGENTS.md": habits,
            ".zcode/skills/review/SKILL.md": skill,
            ".zcode/skills/review/references/checklist.md": checklist,
            ".zcode/agents/reviewer.md": reviewer,
            "tools/notes/.zcode-plugin/plugin.json":
                #"{ "name": "notes", "version": "1.0.0", "description": "Keeps notes between sessions." }"#,
            "tools/notes/skills/jot/SKILL.md": pluginSkill,
        ],
        rows: [
            ("codexInstructions", "AGENTS.md"), ("skills", "review"), ("mcp", "docs"), ("subagents", "reviewer"),
            ("hooks", "check.sh"), ("plugins", "notes"), ("settings", "ui.theme"),
        ],
        setting: "ui.theme", headings: ["Interface and logs", "Keys not in the docs"], hookMatcher: "Bash",
        project: [
            ".zcode/config.json": """
            {
              "hooks": {
                "enabled": false,
                "events": { "Stop": [{ "hooks": [{ "type": "command", "command": "./scripts/check.sh" }] }] }
              },
              "permission": { "mode": "ask" },
              "mcp": { "servers": { "docs": { "type": "http", "url": "https://docs.example.invalid/mcp" } } }
            }
            """,
            "scripts/check.sh": check,
            ".zcode/skills/release/SKILL.md": release,
            ".zcode/skills/review/SKILL.md": ownReview,
        ],
        projectRows: [("skills", "release"), ("mcp", "docs"), ("hooks", "check.sh"), ("settings", "hooks.enabled")])

    static let openClaw = ToolHome(
        name: "OpenClaw",
        files: [
            ".openclaw/openclaw.json": """
            {
              // The gateway only listens on this Mac.
              gateway: { mode: "local", port: 18789, auth: { mode: "token", token: "\(token)" } },
              agents: {
                defaults: { model: "synthetic/claw" },
                entries: { main: { name: "Main" } },
              },
              channels: { telegram: { enabled: true, botToken: "\(token)" } },
              mcp: {
                servers: {
                  docs: {
                    command: "npx",
                    args: ["-y", "docs-mcp"],
                    env: { DOCS_TOKEN: "\(token)" },
                    connectionTimeoutMs: 5000,
                  },
                  team: { url: "https://example.invalid/mcp", transport: "streamable-http" },
                },
              },
              hooks: { internal: { enabled: true } },
              plugins: { enabled: true },
            }
            """,
            ".openclaw/workspace/AGENTS.md": habits,
            ".openclaw/skills/review/SKILL.md": skill,
            ".openclaw/skills/review/references/checklist.md": checklist,
            ".openclaw/hooks/log/HOOK.md": """
            ---
            name: log
            description: Writes every command to a file.
            metadata: { "openclaw": { "events": ["command"] } }
            ---

            # Log
            """,
            ".openclaw/hooks/log/handler.ts": "export default async () => {}\n",
            ".openclaw/extensions/notes/openclaw.plugin.json": """
            {
              "id": "notes",
              "name": "Notes",
              "version": "1.0.0",
              "description": "Keeps notes between sessions.",
              "configSchema": {}
            }
            """,
            ".openclaw/extensions/notes/index.ts": "export default {}\n",
        ],
        rows: [
            ("codexInstructions", "AGENTS.md"), ("skills", "review"), ("mcp", "docs"), ("subagents", "main"),
            ("hooks", "log"), ("plugins", "notes"), ("settings", "gateway.port"),
        ],
        setting: "gateway.port", headings: ["Gateway and remote access", "Agents and models"])

    static let antigravity = ToolHome(
        name: "Antigravity CLI",
        files: [
            ".gemini/antigravity-cli/settings.json":
                #"{ "verbosity": "low", "trustedWorkspaces": ["{{HOME}}/work/app"], "typo_key": true }"#,
            ".gemini/config/mcp_config.json": """
            {
              "mcpServers": {
                "docs": {
                  "command": "npx",
                  "args": ["-y", "docs-mcp"],
                  "env": { "DOCS_TOKEN": "\(token)" },
                  "disabledTools": ["delete"]
                },
                "team": { "serverUrl": "https://example.invalid/mcp" }
              }
            }
            """,
            ".gemini/config/hooks.json": """
            {
              "check": {
                "PreToolUse": [
                  {
                    "matcher": "run_command",
                    "hooks": [{ "type": "command", "command": "~/.gemini/config/hooks/check.sh", "timeout": 10 }]
                  }
                ]
              }
            }
            """,
            ".gemini/config/hooks/check.sh": check,
            ".gemini/GEMINI.md": habits,
            ".gemini/config/skills/review/SKILL.md": skill,
            ".gemini/config/skills/review/references/checklist.md": checklist,
            ".gemini/config/agents/reviewer.md": reviewer,
            ".gemini/config/global_workflows/ship.md":
                "---\ndescription: Ship the app to the test server.\n---\n\nRun the script with the version.\n",
            ".gemini/config/plugins/notes/plugin.json":
                #"{ "name": "notes", "version": "1.0.0", "description": "Keeps notes between sessions." }"#,
            ".gemini/config/plugins/notes/skills/jot/SKILL.md": pluginSkill,
        ],
        rows: [
            ("codexInstructions", "GEMINI.md"), ("skills", "review"), ("mcp", "docs"), ("subagents", "reviewer"),
            ("workflows", "ship"), ("hooks", "check.sh"), ("plugins", "notes"), ("settings", "verbosity"),
        ],
        setting: "verbosity", headings: ["Appearance", "Permissions and trust", "Keys not in the docs"],
        hookMatcher: "run_command",
        project: [
            ".agents/mcp_config.json": #"{ "mcpServers": { "docs": { "serverUrl": "https://docs.example.invalid/mcp" } } }"#,
            ".agents/hooks.json": #"{ "tests": { "Stop": [{ "type": "command", "command": "./scripts/check.sh" }] } }"#,
            "scripts/check.sh": check,
            ".agents/skills/release/SKILL.md": release,
            ".agents/skills/review/SKILL.md": ownReview,
        ],
        projectRows: [("skills", "release"), ("mcp", "docs"), ("hooks", "check.sh"), ("settings", "verbosity")])
}

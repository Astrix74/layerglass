// Builds a large configuration for regression tests of the whole window, covering 16 project paths with session IDs, 35
// registered but unused directories, 42 extra skills and 12 hook handlers. It includes projects with the same name,
// long names and script references for several platforms.

import XCTest

enum BusyHome {
    /// Projects the tool has actually used. The list includes long names for the project picker.
    static let used = [
        "quick-translator", "sketch", "harbor", "cedar-erp", "meadow", "notebook-markdown-conversation-export",
        "harness-smoke-tests", "design-system-playground", "release-notes-generator", "customer-support-console",
        "data-pipeline-orchestrator", "mobile-onboarding-flows", "pricing-experiments", "infrastructure-as-code",
        "documentation-site",
    ]

    /// The number of registered directories with no record of actual use.
    static let unused = 35

    /// The number of skills added to the base fixture.
    static let skills = 42

    /// Other events that use the same long command. PreToolUse also has a separate handler.
    private static let events = [
        "SessionStart", "UserPromptSubmit", "PermissionRequest", "PostToolUse", "PostToolUseFailure", "Stop",
        "SubagentStop", "Notification", "PreCompact", "SessionEnd",
    ]

    /// With an empty or unset HOME on MSYS or Cygwin, the command tries a missing .cmd file. With HOME set, it runs the
    /// .sh file only if it exists and is executable.
    static let command =
        "if [ -z \"${HOME-}\" ]; then case \"${OSTYPE-}\" in msys*|cygwin*) "
        + "\"${HOME-}/.orca/agent-hooks/claude-hook.cmd\" ;; esac; "
        + "elif [ -f \"${HOME-}/.orca/agent-hooks/claude-hook.sh\" ] && [ -x \"${HOME-}/.orca/agent-hooks/claude-hook.sh\" ]; "
        + "then ORCA_HOOK_AGENT_PID=\"${PPID:-}\"; export ORCA_HOOK_AGENT_PID; "
        + "/bin/sh \"${HOME-}/.orca/agent-hooks/claude-hook.sh\"; "
        + "else { command -p cat 2>/dev/null || cat; } >/dev/null 2>&1 || :; printf '{}\\n'; fi"

    /// The script named in the command. Line 11 defaults a variable ending in TOKEN to the value of another variable.
    static let script = """
        #!/bin/sh
        orca_hook_printed=
        orca_hook_answer=
        orca_hook_decides=
        orca_hook_finish() {
          [ -z "$orca_hook_printed" ] || return 0
          if [ -n "$orca_hook_answer" ]; then printf '%s\\n' "$orca_hook_answer"; else printf '{}\\n'; fi
        }
        trap orca_hook_finish EXIT
        : "${ORCA_PANE_KEY:=${ORCA_AGENT_PANE:-}}"
        : "${ORCA_AGENT_LAUNCH_TOKEN:=${ORCA_AGENT_LAUNCH:-}}"
        export ORCA_PANE_KEY ORCA_AGENT_LAUNCH_TOKEN
        payload=$(cat)

        """

    /// Prepares the app for launch with a temporary home folder populated with the large configuration.
    @MainActor
    static func app(for test: XCTestCase, language: String = "en") throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: test, language: language)
        let home = try TestEnvironment.home(of: app).path
        // Previously used projects have session records. Other directories have only registration entries.
        var projects: [String: Any] = [:]
        for (number, name) in used.enumerated() {
            try TestEnvironment.write("# \(name)\n", to: "work/\(name)/CLAUDE.md", for: app)
            projects["\(home)/work/\(name)"] = ["hasTrustDialogAccepted": true, "lastSessionId": "fake-\(number)"]
        }
        // Create another project named harbor at a different path.
        try TestEnvironment.write("# harbor\n", to: "Developer/harbor/CLAUDE.md", for: app)
        projects["\(home)/Developer/harbor"] = ["hasTrustDialogAccepted": true, "lastSessionId": "fake-twin"]
        for number in 1...unused {
            let name = String(format: "scratch-%02d", number)
            try TestEnvironment.write("notes\n", to: "scratch/\(name)/notes.txt", for: app)
            projects["\(home)/scratch/\(name)"] = ["hasTrustDialogAccepted": false]
        }
        try write(["projects": projects], to: ".claude.json", for: app)
        // Each skill has its own set of files in its directory.
        for number in 1...skills {
            let name = String(format: "skill-%02d", number)
            try TestEnvironment.write(
                "---\nname: \(name)\ndescription: A fake skill, number \(number) of many.\n---\n\n# \(name)\n",
                to: ".claude/skills/\(name)/SKILL.md", for: app)
            for file in ["scripts/run.sh", "references/usage.md", "references/examples.md", "assets/template.txt"] {
                try TestEnvironment.write("fake \(file)\n", to: ".claude/skills/\(name)/\(file)", for: app)
            }
        }
        // Attach the long command to eleven events and configure a separate guard handler for Bash.
        let orca: [String: Any] = ["type": "command", "command": command, "timeout": 10]
        var hooks: [String: Any] = [:]
        for event in events {
            hooks[event] = [["hooks": [orca]]]
        }
        hooks["PreToolUse"] = [
            ["matcher": "Bash", "hooks": [["type": "command", "command": "python3 \(home)/.claude/hooks/pre_tool_use_guard.py"]]],
            ["matcher": "*", "hooks": [orca]],
        ]
        try write(
            [
                "model": "opus",
                "outputStyle": "concise",
                "env": [
                    "ANTHROPIC_BASE_URL": "https://gateway.example.test",
                    "GITHUB_TOKEN": "not-a-real-token-synthetic",
                ],
                "hooks": hooks,
            ], to: ".claude/settings.json", for: app)
        try TestEnvironment.write(script, to: ".orca/agent-hooks/claude-hook.sh", for: app)
        try TestEnvironment.write("import sys\nsys.exit(0)\n", to: ".claude/hooks/pre_tool_use_guard.py", for: app)
        return app
    }

    /// Encodes structured data as JSON and writes it to the temporary home folder. The encoder escapes quotes in
    /// commands.
    @MainActor
    private static func write(_ value: [String: Any], to rel: String, for app: XCUIApplication) throws {
        let data = try JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys])
        try TestEnvironment.write(String(decoding: data, as: UTF8.self) + "\n", to: rel, for: app)
    }
}

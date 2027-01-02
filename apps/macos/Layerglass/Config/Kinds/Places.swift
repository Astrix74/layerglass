// Locations for each kind appear beside group names and in hints for empty kinds. These paths are for display only. The
// core reads the files. Its corresponding paths are `MANAGED_FOLDER` in `tools/claude/mod.rs` and `SYSTEM_FOLDER` in
// `tools/codex/mod.rs`. The paths follow the official Claude Code documentation at
// <https://code.claude.com/docs/en/claude-directory> and <https://code.claude.com/docs/en/managed-settings> and the
// Codex documentation at <https://learn.chatgpt.com/docs/build-skills> and
// <https://learn.chatgpt.com/docs/config-file/config-advanced>.

import Foundation

/// Locations on disk for items of each kind.
enum Places {
    /// The folder for administrator-managed Claude Code files on macOS.
    static let claudeManaged = "/Library/Application Support/ClaudeCode"
    /// The directory for system-wide Codex configuration.
    static let codexSystem = "/etc/codex"
    /// Personal Codex skills live here, outside Codex's own directory.
    static let codexUserSkills = "~/.agents/skills"

    /// The placeholder for the user's chosen name in the hint for an empty kind, as in `skills/<name>/SKILL.md`.
    static var name: String { String(localized: "<name>") }
}

/// When grouping by source, shows each source's location beside the group name. Sources without a listed location get
/// no path.
struct SourcePlaces: Sendable {
    var managed: String? = nil
    var user: String? = nil
    /// Project locations relative to the project folder, such as `.claude/skills`. Includes other locations used by
    /// older formats.
    var project: [String] = []
    var local: String? = nil
    var synced: String? = nil
    /// Older formats and locations that get their own groups, such as commands and custom prompts.
    var apart: [ItemGroup: String] = [:]
}

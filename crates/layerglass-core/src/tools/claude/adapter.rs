//! The registry calls the dedicated reader through this adapter. The reader preserves Claude Code's
//! own interpretation of versions, projects, and annotations in file contents.
use crate::{
    PreviewDirectory, Roots,
    agents::AgentCommand,
    format::json::Node,
    model::ToolInstallation,
    model::{FileRole, KindId, Tool, ToolHeading, ToolId},
    reading::Builder,
    reading::setups::Found,
    sessions::SessionFormat,
    sources::{ConfiguredPath, Masker},
    tools::{ClientPreference, DocsPage, Label, Place, ToolAdapter, ToolInfo},
};
use std::path::Path;
/// The tool's stateless entry point for scans.
pub(crate) struct ClaudeCode;
/// Static identifying information for Claude Code.
static INFO: ToolInfo = ToolInfo {
    texts: Some(&super::texts::TEXTS),
    code: ToolId::ClaudeCode.code,
    key: "claudeCode",
    aliases: &["claude", "claudecode", "cc"],
    docs: DocsPage::new(
        "https://code.claude.com/docs/en/claude-directory",
        "https://code.claude.com/docs/zh-CN/claude-directory",
    ),
    name: "Claude Code",
    root: ".claude",
    project_files: &["CLAUDE.md", "CLAUDE.local.md", ".mcp.json"],
    desktop: &[],
    bundle_id: None,
    client_preference: ClientPreference::NativeVersion,
    brew: &["claude-code", "claude-code@latest"],
    npm: &["@anthropic-ai/claude-code"],
    command: "claude",
    extra_bins: &[],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: None,
    folder_markers: &[".claude"],
    // Only plugins provide code intelligence. There's no separate place to configure it by hand.
    places: &[
        Place::file(KindId::ClaudeMd, "CLAUDE.md", Some("CLAUDE.md")),
        Place::file(
            KindId::OutputStyles,
            "output-styles/<name>.md",
            Some(".claude/output-styles/<name>.md"),
        ),
        Place::file(
            KindId::Skills,
            "skills/<name>/SKILL.md",
            Some(".claude/skills/<name>/SKILL.md"),
        ),
        Place::key(KindId::Mcp, "mcpServers", "<global>", Some(".mcp.json")),
        Place::file(
            KindId::Subagents,
            "agents/<name>.md",
            Some(".claude/agents/<name>.md"),
        ),
        Place::file(
            KindId::Workflows,
            "workflows/<name>.js",
            Some(".claude/workflows/<name>.js"),
        ),
        Place::key(
            KindId::Messaging,
            "crossSessionInbound",
            "settings.json",
            None,
        ),
        Place::key(
            KindId::Hooks,
            "hooks",
            "settings.json",
            Some(".claude/settings.json"),
        ),
        Place::key(
            KindId::Plugins,
            "enabledPlugins",
            "settings.json",
            Some(".claude/settings.json"),
        ),
        Place::file(
            KindId::Settings,
            "settings.json",
            Some(".claude/settings.json"),
        ),
    ],
};

impl ToolAdapter for ClaudeCode {
    /// Provides Claude Code installation markers and configuration kinds.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }
    /// Reads main sessions and subagent sessions in Claude Code's transcript format.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&super::sessions::Transcripts)
    }
    /// Claude Code accepts noninteractive tasks on standard input.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&super::agent::Claude)
    }
    /// Identifies a Claude Code configuration directory by its subdirectories and distinctive
    /// files.
    fn recognizes(&self, folder: &Path) -> bool {
        super::is_config_folder(folder)
    }
    /// Project and personal configuration directories share the same name.
    fn project_directory(&self) -> Option<&'static str> {
        Some(INFO.root)
    }

    /// Collects Claude Code projects to read later alongside entries from other tools.
    fn records(
        &self,
        b: &mut Builder,
        folder: &Found,
        _: &mut crate::tools::ProjectDatabases,
    ) -> crate::tools::Records {
        super::project::records(b, folder)
    }
    /// Claude Code uses its own discovery process to select the configuration directory.
    fn custom_home(&self, _: &Roots) -> ConfiguredPath {
        ConfiguredPath::Unset
    }
    /// Lists filenames specific to Claude Code that identify the tool.
    fn own_files(&self) -> &'static [&'static str] {
        &super::OWN_FILES
    }
    /// Discovers configuration directories. Uses the version from the installation record if the
    /// version is unknown or several clients are installed.
    fn homes(&self, roots: &Roots, evidence: &ToolInstallation) -> (ToolHeading, Vec<Found>) {
        let (mut heading, folders) = super::discover(roots);
        // Keep native version evidence for a single installation. With multiple clients, use the
        // explicit selection.
        if evidence.installed && (heading.version.is_none() || evidence.clients.len() > 1) {
            heading.version.clone_from(&evidence.version);
        }
        (heading, folders)
    }
    /// Builds a Claude Code configuration report for each configuration directory and project.
    fn read(
        &self,
        b: &mut Builder,
        heading: ToolHeading,
        folders: Vec<crate::tools::ProjectSetup>,
        _: Option<&PreviewDirectory>,
        _: &mut ToolInstallation,
    ) -> Tool {
        super::tool(b.roots(), b, heading, folders)
    }
    /// Looks for imports in Claude Code Markdown files.
    fn markdown_imports(&self, _: Option<FileRole>, _: bool) -> bool {
        true
    }
    /// Rechecks the tool's status even when reading only CLAUDE.md.
    fn refresh_heading(&self, kinds: &[KindId]) -> bool {
        kinds == [KindId::ClaudeMd]
    }
    /// Labels fields in settings and shortcut files with descriptions and the corresponding items.
    fn labels(&self, role: FileRole, key: &str, node: &Node, mask: &Masker<'_>) -> Vec<Label> {
        match role {
            FileRole::UserSettings
            | FileRole::ProjectSettings
            | FileRole::LocalSettings
            | FileRole::ManagedSettings
            | FileRole::GlobalConfig
            | FileRole::Keybindings => super::settings::labels(role, key, node, mask),
            _ => vec![],
        }
    }
}

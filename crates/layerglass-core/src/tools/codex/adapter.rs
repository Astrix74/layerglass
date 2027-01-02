//! Connects the registry to the tool's own reader. The tool determines how to interpret versions,
//! projects, and annotations in file contents.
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
/// The stateless entry point for scanning this tool.
pub(crate) struct Codex;
static INFO: ToolInfo = ToolInfo {
    texts: Some(&super::texts::TEXTS),
    code: ToolId::Codex.code,
    key: "codex",
    aliases: &["codex", "cx"],
    docs: DocsPage::english(
        "https://learn.chatgpt.com/docs/config-file/config-advanced#config-and-state-locations",
    ),
    name: "Codex",
    root: ".codex",
    project_files: &["AGENTS.override.md"],
    // ChatGPT.app/Contents/Info.plist uses this identifier in 26.1218.51550. The bundle name only
    // locates candidates.
    desktop: &["Codex", "ChatGPT"],
    bundle_id: Some("com.openai.codex"),
    client_preference: ClientPreference::CliVersion,
    brew: &["codex"],
    npm: &["@openai/codex"],
    command: "codex",
    extra_bins: &[],
    desktop_brew: &[],
    desktop_cli: Some("Resources/codex-cli/codex-package.json"),
    config_env: None,
    folder_markers: &[".codex"],
    places: &[
        Place::file(KindId::CodexInstructions, "AGENTS.md", Some("AGENTS.md")),
        Place::file(KindId::CodexMemories, "memories", None),
        Place::file(
            KindId::CodexSkills,
            "~/.agents/skills/<name>/SKILL.md",
            Some(".agents/skills/<name>/SKILL.md"),
        ),
        Place::key(
            KindId::CodexMcp,
            "mcp_servers",
            "config.toml",
            Some(".codex/config.toml"),
        ),
        Place::file(
            KindId::CodexSubagents,
            "agents/<name>.toml",
            Some(".codex/agents/<name>.toml"),
        ),
        Place::key(KindId::CodexPlugins, "plugins", "config.toml", None),
        Place::file(KindId::CodexHooks, "hooks.json", Some(".codex/hooks.json")),
        Place::file(
            KindId::CodexRules,
            "rules/<name>.rules",
            Some(".codex/rules/<name>.rules"),
        ),
        Place::file(
            KindId::CodexConfig,
            "config.toml",
            Some(".codex/config.toml"),
        ),
    ],
};

impl ToolAdapter for Codex {
    /// Provides Codex installation markers and configuration kinds.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }
    /// Reads main sessions and subagents in the Codex session record format.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&super::sessions::Rollouts)
    }
    /// The Codex `exec` subcommand accepts noninteractive tasks.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&super::agent::Codex)
    }
    /// Checks the directory structure and files specific to Codex to identify a Codex configuration
    /// directory.
    fn recognizes(&self, folder: &Path) -> bool {
        super::is_config_folder(folder)
    }
    /// Project and user configuration use the same directory name.
    fn project_directory(&self) -> Option<&'static str> {
        Some(INFO.root)
    }

    /// Extracts Codex projects to read later alongside entries from other tools.
    fn records(
        &self,
        b: &mut Builder,
        folder: &Found,
        _: &mut crate::tools::ProjectDatabases,
    ) -> crate::tools::Records {
        super::project::records(b, folder)
    }
    /// Codex uses its own discovery process to select the configuration directory.
    fn custom_home(&self, _: &Roots) -> ConfiguredPath {
        ConfiguredPath::Unset
    }
    /// Lists file names specific to Codex that identify it.
    fn own_files(&self) -> &'static [&'static str] {
        &super::OWN_FILES
    }
    /// Uses installation records to find Codex configuration directories and the version.
    fn homes(&self, roots: &Roots, evidence: &ToolInstallation) -> (ToolHeading, Vec<Found>) {
        super::discover(roots, evidence)
    }
    /// Builds the Codex configuration report by configuration directory and project.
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
    // Read instructions as written. See
    // https://learn.chatgpt.com/docs/agent-configuration/agents-md.
    fn markdown_imports(&self, role: Option<FileRole>, explicit: bool) -> bool {
        !explicit && role != Some(FileRole::CodexInstructions)
    }
    /// Labels Codex configuration keys with descriptions and corresponding items according to the
    /// file's role.
    fn labels(&self, role: FileRole, key: &str, node: &Node, _: &Masker<'_>) -> Vec<Label> {
        match role {
            FileRole::CodexConfig
            | FileRole::CodexProfile
            | FileRole::CodexProjectConfig
            | FileRole::CodexSystemConfig
            | FileRole::CodexManagedConfig
            | FileRole::CodexRequirements
            | FileRole::CodexInstructions => super::config::labels(role, key, node),
            _ => vec![],
        }
    }
}

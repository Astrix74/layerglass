//! The Antigravity CLI adapter defines installation locations and module entry points. The tool's
//! source isn't public, so the rules are checked against official documentation, release notes, and
//! the help bundled with CLI 1.6.4. See `docs/tools/antigravity.md`.
/// Commands and events for a single review or edit.
mod agent;
/// Checks validity and resolves name conflicts for skills, agents, and workflows.
mod definitions;
/// Manifest filters.
mod filter;
/// When rule files load.
mod guidance;
/// Front matter for rules, skills, and agents.
mod header;
/// Hooks for each event.
mod hooks;
/// Directories to read and their precedence when names match.
mod layers;
/// Additional content listed in manifests.
mod manifest;
/// MCP servers.
mod mcp;
/// Plugin contents and whether each plugin is enabled.
mod plugins;
/// Evaluation order for each kind of rule.
mod rules;
/// Field definitions for personal settings.
mod schema;
/// Locally stored sessions.
mod sessions;
/// Personal settings and keyboard shortcuts.
mod settings;
/// Contents of standard directories.
mod sources;
/// How plugins, manifests, and trust affect an item.
mod standing;
/// Descriptions of settings, fields, and events.
mod texts;
/// Trusted directories.
mod trust;

/// Local projects saved by this tool.
mod projects;

use super::FileRules;
use crate::Roots;
use crate::agents::AgentCommand;
use crate::model::{KindId, declaration::Category};
use crate::reading::command::Rule;
use crate::sessions::SessionFormat;
use crate::sources::declarations::ServerKeys;
use crate::sources::{Discovery, Format};
use crate::tools::{ClientPreference, DocsPage, Place, ToolInfo};
use std::path::Path;

const ROOT: &str = ".gemini/antigravity-cli";

/// Keeps no state across scans. Each call uses only the current grant.
pub(super) struct AntigravityCli;

/// Fixed identification details for Antigravity CLI.
static INFO: ToolInfo = ToolInfo {
    texts: Some(&texts::TEXTS),
    code: 7,
    key: "antigravityCli",
    aliases: &["agy", "antigravity", "antigravitycli"],
    docs: DocsPage::english("https://antigravity.google/docs/customization-discovery/?tab=cli"),
    name: "Antigravity CLI",
    root: ROOT,
    project_files: &[],
    desktop: &[],
    bundle_id: None,
    client_preference: ClientPreference::DiscoveryOrder,
    brew: &["antigravity-cli"],
    npm: &[],
    command: "agy",
    extra_bins: &[],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: None,
    folder_markers: &[],
    places: &[
        Place::file(
            KindId::CodexInstructions,
            "~/.gemini/GEMINI.md",
            Some("AGENTS.md"),
        ),
        Place::file(
            KindId::Skills,
            "~/.gemini/config/skills/<name>/SKILL.md",
            Some(".agents/skills/<name>/SKILL.md"),
        ),
        Place::key(
            KindId::Mcp,
            "mcpServers",
            "~/.gemini/config/mcp_config.json",
            Some(".agents/mcp_config.json"),
        ),
        Place::file(
            KindId::Subagents,
            "~/.gemini/config/agents/<name>.md",
            Some(".agents/agents/<name>.md"),
        ),
        Place::file(
            KindId::Workflows,
            "~/.gemini/config/global_workflows/<name>.md",
            Some(".agents/workflows/<name>.md"),
        ),
        Place::file(
            KindId::Hooks,
            "~/.gemini/config/hooks.json",
            Some(".agents/hooks.json"),
        ),
        Place::file(
            KindId::Plugins,
            "~/.gemini/config/plugins/<name>/plugin.json",
            Some(".agents/plugins/<name>/plugin.json"),
        ),
        Place::file(KindId::Settings, "settings.json", None),
    ],
};
impl FileRules for AntigravityCli {
    /// Reads sessions from local records.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&sessions::Transcripts)
    }
    /// Runs one task through the selected client's command line.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&agent::Antigravity)
    }

    /// Determines the transport from the command or address. Prefers `serverUrl` for the address.
    fn server_keys(&self) -> ServerKeys {
        ServerKeys {
            transport: &[],
            url: &["serverUrl", "url"],
            command_transport: Some("stdio"),
            url_transport: Some("streamable-http"),
            ..ServerKeys::default()
        }
    }

    /// How commands run and where path resolution starts. See
    /// <https://antigravity.google/docs/hooks/#hook-handler-configuration>.
    fn command(
        &self,
        kind: Category,
        key: &str,
        _source: &crate::sources::SourceFile,
    ) -> Option<Rule> {
        match (kind, key) {
            (Category::Hooks, "command")
            | (Category::Settings, "title.command" | "statusLine.command") => Some(Rule {
                shell: true,
                ..Rule::default()
            }),
            (Category::Mcp, _) => Some(Rule {
                cwd: &["cwd"],
                ..Rule::default()
            }),
            _ => None,
        }
    }

    /// Provides installation markers and configuration kinds for Antigravity CLI.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }

    /// Looks for Antigravity CLI markers in each project configuration layer.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        layers::Project::new(roots, dir).marked()
    }

    /// MCP files and plugin manifests allow comments and trailing commas. Other JSON files use
    /// standard syntax. The tool creates an empty MCP file on first run.
    fn format(&self, kind: Category, path: &Path) -> Format {
        match kind {
            Category::Mcp => Format::JsoncOrBlank,
            Category::Plugins => Format::Jsonc,
            _ if path.extension().is_some_and(|s| s == "json") => Format::JsonIgnoringBom,
            _ => Format::ByExtension,
        }
    }

    /// Registers local projects and the files that store their records.
    fn records(
        &self,
        b: &mut crate::reading::Builder,
        home: &Path,
        _: &mut super::ProjectDatabases,
    ) -> super::Records {
        projects::records(b, home)
    }

    /// Registers sources and determines which configuration takes effect under Antigravity CLI
    /// rules.
    fn collect(&self, scan: &mut Discovery<'_>, _record: Option<&super::ProjectRecord>) {
        rules::collect(scan);
    }
}

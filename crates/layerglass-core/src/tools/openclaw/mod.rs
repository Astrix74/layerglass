//! OpenClaw adapter with installation paths and module entry points. The rules were checked against
//! the public source for 2026.12.21. See `docs/tools/openclaw.md`. The state directory and
//! configured workspaces determine the sources. Opening a project directory doesn't change them.
/// Commands and events for a single review or edit.
mod agent;
/// Settings for the built-in agent.
mod agent_settings;
/// Agent roster and workspaces.
mod agents;
/// Conditions the field table can't express.
mod checks;
/// Commands supplied by plugins.
mod commands;
/// Read access to configured directories.
mod folders;
/// Front matter for skills and hooks.
mod header;
/// Internal Gateway hooks.
mod hooks;
/// Reads the main configuration and included files.
mod includes;
/// Workspace bootstrap files.
mod instructions;
/// MCP servers.
mod mcp;
/// The merged configuration and the source of each value.
mod merged;
/// Paths to the state directory and main configuration.
mod places;
/// Plugin manifests, switches, and contents.
mod plugins;
/// Errors that invalidate the entire configuration.
mod problems;
/// The order in which rules run.
mod rules;
/// The configuration file's field table.
mod schema;
/// Locally stored sessions.
mod sessions;
/// Other settings.
mod settings;
/// Skill sources, switches, and precedence for duplicate names.
mod skills;
/// Bilingual descriptions of settings and fields.
mod texts;

use super::FileRules;
use crate::agents::AgentCommand;
use crate::model::KindId;
use crate::reading::command::{Base, Rule};
use crate::sessions::SessionFormat;
use crate::sources::ConfiguredPath;
use crate::sources::declarations::ServerKeys;
use crate::{
    Roots,
    model::declaration::Category,
    sources::{self, Discovery},
    tools::{ClientPreference, DocsPage, Place, ToolInfo},
};
use std::path::Path;

/// Keeps no state between scans. Uses only the access granted at the time of each call.
pub(super) struct OpenClaw;

/// Fixed identifying information for OpenClaw.
static INFO: ToolInfo = ToolInfo {
    texts: Some(&texts::TEXTS),
    code: 6,
    key: "openClaw",
    aliases: &["openclaw"],
    docs: DocsPage::new(
        "https://docs.openclaw.ai/gateway/configuration",
        "https://docs.openclaw.ai/zh-CN/gateway/configuration",
    ),
    name: "OpenClaw",
    root: places::ROOT,
    project_files: &[],
    desktop: &["OpenClaw"],
    bundle_id: None,
    client_preference: ClientPreference::DiscoveryOrder,
    brew: &["openclaw", "openclaw-cli"],
    npm: &["openclaw"],
    command: "openclaw",
    extra_bins: &[],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: Some(places::CONFIG),
    folder_markers: &["openclaw.json"],
    places: &[
        Place::file(KindId::CodexInstructions, "workspace/AGENTS.md", None),
        Place::file(KindId::Skills, "skills/<name>/SKILL.md", None),
        Place::key(KindId::Mcp, "mcp.servers", "openclaw.json", None),
        Place::key(KindId::Subagents, "agents.entries", "openclaw.json", None),
        Place::file(KindId::Hooks, "hooks/<name>/HOOK.md", None),
        Place::file(
            KindId::Plugins,
            "extensions/<name>/openclaw.plugin.json",
            None,
        ),
        Place::file(KindId::Settings, "openclaw.json", None),
    ],
};

impl FileRules for OpenClaw {
    /// Reads sessions from local records.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&sessions::Transcripts)
    }
    /// Runs a single task through the selected client's command line.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&agent::OpenClaw)
    }

    /// Reads `type` if `transport` is absent.
    fn server_keys(&self) -> ServerKeys {
        ServerKeys {
            transport: &["transport", "type"],
            command_transport: Some("stdio"),
            url_transport: Some("sse"),
            ..ServerKeys::default()
        }
    }

    /// How to run the command and where to resolve paths.
    /// <https://docs.openclaw.ai/plugins/bundles>
    fn command(
        &self,
        kind: Category,
        key: &str,
        source: &crate::sources::SourceFile,
    ) -> Option<Rule> {
        let plugin = source.plugin_root.is_some();
        match (kind, key) {
            (Category::Mcp, _) if plugin => Some(Rule {
                relative_to: Some(Base::File),
                variables: if source.plugin_data.is_some() {
                    &[
                        ("CLAUDE_PLUGIN_ROOT", Base::Plugin),
                        ("PLUGIN_ROOT", Base::Plugin),
                        ("PLUGIN_DATA", Base::Data),
                    ]
                } else {
                    &[("CLAUDE_PLUGIN_ROOT", Base::Plugin)]
                },
                cwd: &["cwd", "workingDirectory"],
                resolve_program: true,
                // Substitute only variables in Agent Plugins arguments. Leave relative paths to be
                // resolved against the working directory.
                // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts#L159-L162>
                resolve_args: source.plugin_data.is_none(),
                ..Rule::default()
            }),
            (Category::Mcp | Category::LanguageServers, _) => Some(Rule {
                cwd: &["cwd", "workingDirectory"],
                ..Rule::default()
            }),
            (Category::Settings, "secrets.providers") => Some(Rule {
                each: true,
                credential: true,
                ..Rule::default()
            }),
            _ => None,
        }
    }

    /// Provides OpenClaw's installation markers and configuration categories.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }

    /// Reads the state directory specified by OpenClaw.
    fn custom_home(&self, roots: &Roots) -> ConfiguredPath {
        sources::named_path(roots, places::STATE)
    }

    /// The configuration determines the workspaces. Temporarily opening a project directory has no
    /// effect.
    fn preview(&self) -> bool {
        false
    }

    /// Reads the main configuration, included files, and plugin manifests as JSON5. Agent Plugins
    /// manifests live at the plugin directory root and require strict JSON.
    fn format(&self, kind: Category, path: &Path) -> sources::Format {
        match kind {
            Category::Plugins if plugins::strict(path) => sources::Format::ByExtension,
            Category::Settings | Category::IncludedConfiguration | Category::Plugins => {
                sources::Format::Json5
            }
            _ => sources::Format::ByExtension,
        }
    }

    /// Collects sources from the OpenClaw configuration and workspaces and determines which take
    /// effect.
    fn collect(&self, scan: &mut Discovery<'_>, _record: Option<&super::ProjectRecord>) {
        rules::collect(scan);
    }
}

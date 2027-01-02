//! Kimi Code installation locations, configuration entry points and reading rules. `directories`
//! registers files and `rules` evaluates each item in Kimi's own load order. The rules follow
//! source code at a pinned commit. See `docs/tools/kimi.md` for differences from Kimi.
/// Commands and events for a single review or edit.
mod agent;
/// Format checks the field table can't express.
mod checks;
/// Commands supplied by plugins.
mod commands;
/// User configuration and administrator configuration fragments.
mod configs;
/// Additional skill and agent directories specified in settings.
mod configured;
/// Validity, disabled state and name resolution for skills and agents.
mod definitions;
/// Registers files in each layer.
mod directories;
/// Clients and legacy settings for experimental features.
mod experimental;
/// Search scope and traversal order for skill and agent files.
mod extensions;
/// Front matter for skills and agents.
mod header;
/// Hooks.
mod hooks;
/// Manual skill invocation and visibility to the model.
mod invocation;
/// The project's `local.toml`.
mod local;
/// The administrator's system directory.
mod managed;
/// MCP servers.
mod mcp;
/// Installed plugins and their contents.
mod plugins;
/// Administrator restrictions.
mod policy;
/// Splits settings according to the catalog.
mod rows;
/// Determines the order in which rules run.
mod rules;
/// The field table for `config.toml`.
mod schema;
/// Sessions stored locally.
mod sessions;
/// Setting values and precedence between the two configurations.
mod settings;
/// Skill switches.
mod switches;
/// Terminal preferences.
mod terminal;
/// Bilingual descriptions of settings and item fields.
mod texts;
/// Reads TOML files.
mod toml;
/// Project trust status.
mod trust;

/// Local projects saved by this tool.
mod projects;

use super::FileRules;
use crate::agents::AgentCommand;
use crate::model::{KindId, declaration::Category};
use crate::reading::command::{Base, Rule};
use crate::sessions::SessionFormat;
use crate::sources::ConfiguredPath;
use crate::sources::declarations::ServerKeys;
use crate::{Roots, fs::paths, sources};
use crate::{
    sources::Discovery,
    tools::{ClientPreference, DocsPage, Place, ToolInfo},
};
use std::path::Path;
/// Keeps no state across scans and uses only the current authorization on each call.
pub(super) struct KimiCode;
/// Fixed identifying information for Kimi Code.
static INFO: ToolInfo = ToolInfo {
    texts: Some(&texts::TEXTS),
    code: 5,
    key: "kimiCode",
    aliases: &["kimi", "kimicode"],
    docs: DocsPage::new(
        "https://moonshotai.github.io/kimi-code/en/configuration/data-locations.html",
        "https://moonshotai.github.io/kimi-code/zh/configuration/data-locations.html",
    ),
    name: "Kimi Code",
    root: ".kimi-code",
    project_files: &[],
    desktop: &["Kimi Code"],
    bundle_id: None,
    client_preference: ClientPreference::DiscoveryOrder,
    brew: &["kimi-code", "kimi-cli"],
    npm: &["@moonshot-ai/kimi-code"],
    command: "kimi",
    extra_bins: &[".kimi-code/bin/kimi", ".local/bin/kimi-code"],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: None,
    folder_markers: &["tui.toml"],
    places: &[
        Place::file(KindId::CodexInstructions, "AGENTS.md", Some("AGENTS.md")),
        Place::file(
            KindId::Skills,
            "skills/<name>/SKILL.md",
            Some(".kimi-code/skills/<name>/SKILL.md"),
        ),
        Place::key(
            KindId::Mcp,
            "mcpServers",
            "mcp.json",
            Some(".kimi-code/mcp.json"),
        ),
        Place::file(
            KindId::Subagents,
            "agents/<name>.md",
            Some(".kimi-code/agents/<name>.md"),
        ),
        Place::key(KindId::Hooks, "hooks", "config.toml", None),
        Place::file(KindId::Plugins, "plugins/installed.json", None),
        Place::file(KindId::Settings, "config.toml", None),
    ],
};
impl FileRules for KimiCode {
    /// Reads sessions from local records.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&sessions::Transcripts)
    }
    /// Runs a single task with the selected client's CLI.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&agent::Kimi)
    }

    /// The `transport` field specifies the connection method.
    fn server_keys(&self) -> ServerKeys {
        ServerKeys {
            transport: &["transport"],
            command_transport: Some("stdio"),
            url_transport: Some("http"),
            ..ServerKeys::default()
        }
    }

    /// How commands run and where path resolution starts.
    /// <https://moonshotai.github.io/kimi-code/en/customization/plugins>
    fn command(
        &self,
        kind: Category,
        key: &str,
        source: &crate::sources::SourceFile,
    ) -> Option<Rule> {
        let plugin = source.plugin_root.is_some();
        match (kind, key) {
            (Category::Hooks, "command") => Some(Rule {
                shell: true,
                relative_to: Some(if plugin { Base::Plugin } else { Base::Project }),
                variables: if plugin {
                    &[
                        ("KIMI_CODE_HOME", Base::Config),
                        ("KIMI_PLUGIN_ROOT", Base::Plugin),
                    ]
                } else {
                    &[]
                },
                ..Rule::default()
            }),
            (Category::Mcp, _) => Some(Rule {
                // Commands in shared repository configuration start in the directory containing the
                // file.
                // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/mcp/app/mcpConfig/configLoader.ts#L97-L103>
                relative_to: Some(if plugin {
                    Base::Plugin
                } else if Path::new(&source.path).ends_with(".mcp.json") {
                    Base::File
                } else {
                    Base::Project
                }),
                cwd: &["cwd"],
                resolve_program: plugin,
                ..Rule::default()
            }),
            _ => None,
        }
    }

    /// Provides installation markers and configuration kinds for Kimi Code.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }

    /// Identifies a configuration directory by its default name or by the presence of both tui.toml
    /// and config.toml.
    fn recognizes(&self, folder: &Path) -> bool {
        let marker = |file: &str| paths::real_file(&folder.join(file)).is_some();
        paths::real_dir(folder).is_some()
            && (folder
                .file_name()
                .is_some_and(|n| Some(n) == Path::new(INFO.root).file_name())
                || marker("tui.toml") && marker("config.toml"))
    }
    /// Kimi treats an empty MCP file as an empty server list.
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/mcp/app/mcpConfig/mcpJsonFile.ts#L60-L80>
    fn format(&self, kind: crate::model::declaration::Category, path: &Path) -> sources::Format {
        if kind == crate::model::declaration::Category::Mcp
            && matches!(
                path.file_name().and_then(|v| v.to_str()),
                Some("mcp.json" | ".mcp.json")
            )
        {
            sources::Format::JsonOrBlank
        } else {
            sources::Format::ByExtension
        }
    }
    /// Looks for Kimi Code project markers in the current directory and at the repository root.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        // Check both locations. Kimi looks for `.kimi-code/mcp.json` in the current directory and
        // project skills and agents at the repository root. It reads instructions from the root
        // down to the current directory.
        [dir.to_path_buf(), sources::repository(roots, dir, false)]
            .iter()
            .any(|dir| paths::reference_dir(&dir.join(INFO.root)).is_ok())
    }
    /// Reads the configuration directory specified by `KIMI_CODE_HOME`.
    fn custom_home(&self, roots: &Roots) -> ConfiguredPath {
        sources::named_path(roots, "KIMI_CODE_HOME")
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

    /// Collects Kimi Code configuration from the project record, then determines what takes effect
    /// by source.
    fn collect(&self, scan: &mut Discovery<'_>, record: Option<&super::ProjectRecord>) {
        let found = directories::collect(scan, record);
        rules::apply(scan, found);
    }
}

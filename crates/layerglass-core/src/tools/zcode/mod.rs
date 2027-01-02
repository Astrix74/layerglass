//! The scanner uses the ZCode adapter to identify installations and directories. The rules have
//! been checked against the public source for 4.2.0. When the desktop and command-line clients
//! differ and installation evidence is missing, the adapter reports that the result depends on how
//! ZCode starts.
/// Commands and events for a single review or edit.
mod agent;
/// Reads configuration files and accepts or rejects each file as a whole.
mod configs;
/// Skill and storage directories specified in the configuration.
mod configured;
/// Checks named extensions for validity, handles disabled extensions, and resolves duplicate names.
mod definitions;
/// Fixed search locations, compatibility directories, and the project's ancestor directories.
mod directories;
/// Directory layouts for skills, commands, and subagents.
mod extensions;
/// ZCode's front matter syntax.
mod header;
/// Hooks for each event and the global switch.
mod hooks;
/// Server precedence in the desktop and command-line clients.
mod mcp;
/// Names and required fields for named extensions.
mod names;
/// Plugin sources, switches, and contents.
mod plugins;
/// The order in which rules run.
mod rules;
/// The configuration file schema.
mod schema;
/// Checks a single server declaration.
mod server;
/// Sessions stored locally.
mod sessions;
/// Settings, plugin switches, and providers.
mod settings;
/// All switches that disable functionality.
mod switches;
/// Bilingual descriptions of settings, events, and item fields.
mod texts;

/// Local projects saved by ZCode.
mod projects;

use super::FileRules;
use crate::agents::AgentCommand;
use crate::model::{KindId, declaration::Category};
use crate::reading::command::{Base, Rule};
use crate::sessions::SessionFormat;
use crate::sources::declarations::ServerKeys;
use crate::{Roots, fs::paths};
use crate::{
    sources::Discovery,
    tools::{ClientPreference, DocsPage, Place, ToolInfo},
};
use std::path::Path;
/// Keeps no state between scans. Every decision uses only installation records and directories
/// authorized for the current scan.
pub(super) struct ZCode;
static INFO: ToolInfo = ToolInfo {
    texts: Some(&texts::TEXTS),
    code: 4,
    key: "zCode",
    aliases: &["zcode"],
    docs: DocsPage::new(
        "https://zcode.z.ai/en/docs/qa#migrate-config",
        "https://zcode.z.ai/cn/docs/qa#migrate-config",
    ),
    name: "ZCode",
    root: ".zcode",
    project_files: &[".zcode/config.json", "zcode.json"],
    desktop: &["ZCode"],
    bundle_id: None,
    client_preference: ClientPreference::DiscoveryOrder,
    brew: &["zcode"],
    npm: &[],
    command: "zcode",
    extra_bins: &[".zcode/bin/zcode"],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: None,
    folder_markers: &["cli/config.json"],
    places: &[
        Place::file(KindId::CodexInstructions, "AGENTS.md", Some("AGENTS.md")),
        Place::file(
            KindId::Skills,
            "skills/<name>/SKILL.md",
            Some(".zcode/skills/<name>/SKILL.md"),
        ),
        Place::key(
            KindId::Mcp,
            "mcp.servers",
            "cli/config.json",
            Some(".zcode/config.json"),
        ),
        Place::file(
            KindId::Subagents,
            "agents/<name>.md",
            Some(".zcode/agents/<name>.md"),
        ),
        Place::key(
            KindId::Hooks,
            "hooks",
            "cli/config.json",
            Some(".zcode/config.json"),
        ),
        Place::key(
            KindId::Plugins,
            "plugins",
            "cli/config.json",
            Some(".zcode/config.json"),
        ),
        Place::file(KindId::Settings, "cli/config.json", None),
    ],
};
impl FileRules for ZCode {
    /// Reads sessions from local records.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&sessions::Transcripts)
    }
    /// Runs a single task through the selected client's command line.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&agent::ZCode)
    }

    /// Reads `environment` when `env` is missing. Infers the connection method from the command or
    /// address when `type` is missing.
    /// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts#L412-L422>
    fn server_keys(&self) -> ServerKeys {
        ServerKeys {
            env: &["env", "environment"],
            command_transport: Some("stdio"),
            url_transport: Some("http"),
            ..ServerKeys::default()
        }
    }

    /// How the command runs and where path resolution starts.
    /// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/core/src/hooks/configured-runner-input.ts#L81-L120>
    fn command(
        &self,
        kind: Category,
        key: &str,
        source: &crate::sources::SourceFile,
    ) -> Option<Rule> {
        let plugin = source.plugin_root.is_some();
        let hook = kind == Category::Hooks && matches!(key, "process" | "command");
        if !hook && kind != Category::Mcp {
            return None;
        }
        Some(Rule {
            shell: hook && key == "command",
            // For MCP, resolve both the default directory and a relative `cwd` from the directory
            // the configuration applies to.
            // <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/project-config.adapter.ts#L166-L176>
            relative_to: Some(if hook {
                Base::Project
            } else if Path::new(&source.path)
                .parent()
                .is_some_and(|dir| dir.ends_with(".zcode"))
            {
                Base::FileParent
            } else {
                Base::File
            }),
            cwd: if hook { &[] } else { &["cwd"] },
            variables: if hook || plugin {
                &[
                    ("ZCODE_PROJECT_DIR", Base::Project),
                    ("CLAUDE_PROJECT_DIR", Base::Project),
                    ("ZCODE_PLUGIN_ROOT", Base::Plugin),
                    ("CLAUDE_PLUGIN_ROOT", Base::Plugin),
                    ("ZCODE_PLUGIN_DATA", Base::Data),
                    ("CLAUDE_PLUGIN_DATA", Base::Data),
                ]
            } else {
                &[]
            },
            ..Rule::default()
        })
    }

    /// Provides ZCode's installation markers and configuration categories.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }

    /// The home folder's `.zcode` holds personal configuration. Its presence doesn't identify its
    /// parent as a ZCode project.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        directories::chain(roots, dir).iter().any(|dir| {
            *dir != roots.home && paths::reference_dir(&dir.join(".zcode")).is_ok()
                || INFO
                    .project_files
                    .iter()
                    .any(|file| paths::real_file(&dir.join(file)).is_some())
        })
    }
    /// Registers local projects and the files that store their records.
    fn records(
        &self,
        b: &mut crate::reading::Builder,
        home: &Path,
        databases: &mut super::ProjectDatabases,
    ) -> super::Records {
        projects::records(b, home, databases)
    }

    /// Collects ZCode's configuration sources and determines which declarations take effect.
    fn collect(&self, scan: &mut Discovery<'_>, _record: Option<&super::ProjectRecord>) {
        let sources = directories::collect(scan, scan.project);
        rules::apply(scan, sources);
    }
}

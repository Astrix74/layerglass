//! The scanner uses the OpenCode adapter to identify installations and directories. File reading,
//! credential protection, and preparation for display use shared core logic.
/// Commands and events for a single review or edit.
mod agent;
/// Overrides, merges, and disabling of extensions with the same name.
mod definitions;
/// Fixed entry points, compatibility directories, and project ancestors.
mod directories;
/// Directory layouts and native IDs for skills, commands, subagents, and plugins.
mod extensions;
/// Field types and disable switches for named extensions.
mod fields;
/// Explicit instructions and local Markdown matching.
mod instructions;
/// How users invoke skills, commands, and agents in OpenCode's interface.
mod invocation;
/// Shortcut names and mappings from legacy names.
mod keybinds;
/// Legacy and current server definitions.
mod mcp;
/// Policy sources, matching, and which items policies disable.
mod policies;
/// Precedence across sources.
mod precedence;
/// Database paths and the project list shared by projects and sessions.
mod projects;
/// Field constraints for legacy and current providers and their models.
mod providers;
/// Expansion of keys at each level in the catalog.
mod rows;
/// File order and the effects of unread sources.
mod rules;
/// Setting types and units of comparison.
mod schema;
/// Locally stored sessions.
mod sessions;
/// Conversion between settings and legacy forms.
mod settings;
/// Skill directories declared in settings.
mod skill_folders;
/// Migration and validation of the entire terminal configuration.
mod terminal;
/// Descriptions of settings and item fields.
mod texts;
/// Named items and special syntax in settings.
mod values;
/// Wildcard syntax for policy resources.
mod wildcard;

use super::FileRules;
use crate::agents::AgentCommand;
use crate::model::KindId;
use crate::reading::command::{Base, Rule};
use crate::sessions::SessionFormat;
use crate::sources::ConfiguredPath;
use crate::sources::declarations::ServerKeys;
use crate::{
    Roots,
    fs::paths,
    model::declaration::Category,
    sources::{self, Discovery, Format},
    tools::{ClientPreference, DocsPage, Place, ToolInfo},
};
use std::path::Path;

/// Caches nothing between scans. All decisions use only the current installation record and
/// authorized directories.
pub(super) struct OpenCode;

/// Checks for a 1.x installation. Extension and terminal settings rules were verified against the
/// 2.x source. For 1.x, lists items of the same name without deciding which take effect. Assumes
/// the current 2.x behavior when there's no version evidence.
fn legacy(version: Option<&str>) -> bool {
    version
        .and_then(|version| version.split('.').next()?.parse::<u32>().ok())
        .is_some_and(|major| major < 2)
}

/// Fixed identifying information for OpenCode.
static INFO: ToolInfo = ToolInfo {
    texts: Some(&texts::TEXTS),
    code: 3,
    key: "openCode",
    aliases: &["opencode"],
    docs: DocsPage::english("https://opencode.ai/docs/config/"),
    name: "OpenCode",
    root: ".config/opencode",
    project_files: &["opencode.json", "opencode.jsonc"],
    desktop: &["OpenCode", "OpenCode Desktop"],
    bundle_id: None,
    client_preference: ClientPreference::DiscoveryOrder,
    brew: &["opencode", "opencode-v2", "opencode-desktop"],
    npm: &["@opencode/cli", "opencode-ai"],
    command: "opencode",
    extra_bins: &[".opencode/bin/opencode"],
    desktop_brew: &["opencode-desktop"],
    desktop_cli: None,
    config_env: None,
    folder_markers: &["opencode.json", "opencode.jsonc"],
    places: &[
        Place::file(KindId::CodexInstructions, "AGENTS.md", Some("AGENTS.md")),
        Place::file(
            KindId::Skills,
            "skills/<name>/SKILL.md",
            Some(".opencode/skills/<name>/SKILL.md"),
        ),
        Place::key(KindId::Mcp, "mcp", "opencode.json", Some("opencode.json")),
        Place::file(
            KindId::Subagents,
            "agents/<name>.md",
            Some(".opencode/agents/<name>.md"),
        ),
        Place::file(
            KindId::Plugins,
            "plugins/<name>.ts",
            Some(".opencode/plugins/<name>.ts"),
        ),
        Place::file(KindId::Settings, "opencode.json", Some("opencode.json")),
    ],
};

impl FileRules for OpenCode {
    /// Reads sessions from local records.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        Some(&sessions::Transcripts)
    }
    /// Runs a single task through the selected client's command line.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        Some(&agent::OpenCode)
    }

    /// The `command` list contains both the program and its arguments. Environment variables go in
    /// `environment`.
    fn server_keys(&self) -> ServerKeys {
        ServerKeys {
            args: None,
            env: &["environment"],
            ..ServerKeys::default()
        }
    }

    /// How to run the command and where to resolve paths.
    /// <https://opencode.ai/docs/mcp-servers/#local>
    fn command(
        &self,
        kind: Category,
        key: &str,
        _source: &crate::sources::SourceFile,
    ) -> Option<Rule> {
        match (kind, key) {
            (Category::Mcp, _) => Some(Rule {
                relative_to: Some(Base::Project),
                cwd: &["cwd"],
                home_cwd: true,
                ..Rule::default()
            }),
            (Category::Settings, name) if name.starts_with("formatter.") => Some(Rule {
                relative_to: Some(Base::Project),
                ..Rule::default()
            }),
            (Category::Settings, name) if name.starts_with("lsp.") => Some(Rule::default()),
            _ => None,
        }
    }

    /// Provides OpenCode's installation markers and configuration categories.
    fn info(&self) -> &'static ToolInfo {
        &INFO
    }
    /// `OPENCODE_CONFIG_DIR` replaces the entire global configuration directory. Only if it's unset
    /// does OpenCode check `XDG_CONFIG_HOME`.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/util/src/global.ts>
    fn custom_home(&self, roots: &Roots) -> ConfiguredPath {
        match sources::named_path(roots, "OPENCODE_CONFIG_DIR") {
            ConfiguredPath::Unset => sources::named_path(roots, "XDG_CONFIG_HOME").join("opencode"),
            dir => dir,
        }
    }
    /// `opencode.json` also accepts comments and trailing commas and uses the same parser as
    /// `.jsonc`. <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts>
    fn format(&self, kind: Category, _path: &Path) -> Format {
        match kind {
            Category::Settings | Category::TerminalSettings => Format::Jsonc,
            _ => Format::ByExtension,
        }
    }
    /// The default database can establish prior use of OpenCode even without personal
    /// configuration.
    fn has_project_database(&self, roots: &Roots) -> bool {
        paths::real_file(&roots.home.join(projects::DATABASE)).is_some()
    }

    /// Only the default configuration can be reliably matched to the default database.
    fn records(
        &self,
        b: &mut crate::reading::Builder,
        home: &Path,
        databases: &mut super::ProjectDatabases,
    ) -> super::Records {
        let roots = b.roots();
        if home != roots.home.join(INFO.root) {
            return super::Records::new();
        }
        databases
            .read(&roots.home, projects::DATABASE, projects::records)
            .unwrap_or_default()
    }

    /// Looks for project configuration entry points at each directory level OpenCode checks.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        directories::directories(roots, dir).iter().any(|p| {
            paths::reference_dir(&p.join(".opencode")).is_ok()
                || INFO
                    .project_files
                    .iter()
                    .any(|f| paths::real_file(&p.join(f)).is_some())
        })
    }
    /// Collects OpenCode configuration sources based on the project path and merges them according
    /// to the rules.
    fn collect(&self, scan: &mut Discovery<'_>, _record: Option<&super::ProjectRecord>) {
        let sources = directories::collect(scan, scan.project);
        rules::apply(scan, sources);
    }
}

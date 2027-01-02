//! Tools that register configuration by file share a common workflow. Each tool implements only
//! [`FileRules`] to specify sources, load order and which configuration takes effect. [`FileTool`]
//! discovers configuration directories, checks project access and builds the report. Tools with
//! substantially different loading behavior (Claude Code and Codex) implement [`ToolAdapter`]
//! directly and bypass this workflow.

use std::path::Path;

use super::{ProjectDatabases, ToolAdapter, ToolInfo};
use crate::agents::AgentCommand;
use crate::fs::paths;
use crate::model::ToolInstallation;
use crate::model::declaration::Category;
use crate::model::{SetupHow, Tool, ToolHeading, ToolId, ToolStatus};
use crate::reading::{
    Builder,
    setups::{Found, same_folder},
};
use crate::sessions::SessionFormat;
use crate::sources::{ConfiguredPath, Discovery, Format, declarations::ServerKeys};
use crate::{PreviewDirectory, Roots};

/// Registers referenced files according to how the command runs.
mod commands;
/// Extracts values and fields at the declaration site.
mod content;
/// Reads the event, match condition and action to run from the hook and its group.
mod hook;
/// Builds project settings from the decisions about what takes effect in each file.
mod merged;
/// Checks project access and registers configuration files and paths to watch.
mod registration;
/// Converts relationships between files into relationships between items.
mod relations;
/// Converts registered sources into setups, kinds and items in the report.
mod report;
/// Reads server connection information.
mod server;

/// Tools that register configuration by file supply only their own rules. `FileTool` handles
/// configuration roots, project access and report generation for all of them.
pub(crate) trait FileRules: Sync {
    /// Fixed installation information and directory markers.
    fn info(&self) -> &'static ToolInfo;

    /// See [`ToolAdapter::sessions`].
    fn sessions(&self) -> Option<&'static dyn SessionFormat>;

    /// See [`ToolAdapter::agent`].
    fn agent(&self) -> Option<&'static dyn AgentCommand>;

    /// Only a directory name or a file unique to the tool can establish its identity. Tools can
    /// impose stricter checks for combinations of markers.
    fn recognizes(&self, folder: &Path) -> bool {
        let info = self.info();
        paths::real_dir(folder).is_some()
            && (folder
                .file_name()
                .is_some_and(|n| Some(n) == Path::new(info.root).file_name())
                || info
                    .folder_markers
                    .iter()
                    .any(|m| paths::real_file(&folder.join(m)).is_some()))
    }

    /// Whether the tool has a unique project entry point beyond the fixed project files.
    fn project_marker(&self, _roots: &Roots, _dir: &Path) -> bool {
        false
    }

    /// The tool interprets any environment variables that control its configuration directory.
    fn custom_home(&self, _roots: &Roots) -> ConfiguredPath {
        ConfiguredPath::Unset
    }

    /// Readers that use only the tool's own workspace skip previews of projects chosen in the
    /// folder picker.
    fn preview(&self) -> bool {
        true
    }

    /// The syntax for reading a registered file. Defaults to the format indicated by the file
    /// extension.
    fn format(&self, _kind: Category, _path: &Path) -> Format {
        Format::ByExtension
    }

    /// Field names the file uses for MCP server connection details.
    fn server_keys(&self) -> ServerKeys {
        ServerKeys::default()
    }

    /// Describes how a command runs by category, action type or setting key. Skips commands with no
    /// known rule.
    fn command(
        &self,
        _kind: Category,
        _key: &str,
        _source: &crate::sources::SourceFile,
    ) -> Option<crate::reading::command::Rule> {
        None
    }

    /// Data outside the user's configuration that independently establishes use of this tool.
    fn has_project_database(&self, _roots: &Roots) -> bool {
        false
    }

    /// Reads projects saved by this setup. Watches regular record files and queries a copy of the
    /// database only during a scan.
    fn records(
        &self,
        _b: &mut Builder,
        _home: &Path,
        _databases: &mut ProjectDatabases,
    ) -> super::Records {
        super::Records::new()
    }

    /// Registers candidates for this scan in the tool's native order and determines which take
    /// effect.
    fn collect(&self, scan: &mut Discovery<'_>, _record: Option<&super::ProjectRecord>);
}

/// The scanner sees only `ToolAdapter`. The shared workflow passes each directory and project
/// separately to the same rules.
pub(super) struct FileTool(pub(super) &'static dyn FileRules);

impl ToolAdapter for FileTool {
    /// Provides installation markers and configuration kinds for the current tool.
    fn info(&self) -> &'static ToolInfo {
        self.0.info()
    }
    /// Selects the current tool's session reader.
    fn sessions(&self) -> Option<&'static dyn SessionFormat> {
        self.0.sessions()
    }
    /// Gets the current tool's command for reviewing sessions and accepting suggestions.
    fn agent(&self) -> Option<&'static dyn AgentCommand> {
        self.0.agent()
    }
    /// Identifies configuration directories by the tool's own markers.
    fn recognizes(&self, folder: &Path) -> bool {
        self.0.recognizes(folder)
    }
    /// Checks the project and its ancestors for a configuration entry point for this tool.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        self.0.project_marker(roots, dir)
    }
    /// Locates a custom configuration directory according to the tool's conventions.
    fn custom_home(&self, roots: &Roots) -> ConfiguredPath {
        self.0.custom_home(roots)
    }
    /// Uses installation records to find default, custom and manually added configuration
    /// directories.
    fn homes(&self, roots: &Roots, evidence: &ToolInstallation) -> (ToolHeading, Vec<Found>) {
        discover(roots, self.0, evidence)
    }
    /// Checks the database location separately only when the configuration directory is missing.
    fn has_project_database(&self, roots: &Roots) -> bool {
        self.0.has_project_database(roots)
    }
    /// Only tools that support opening projects use the project inventory.
    fn supports_projects(&self) -> bool {
        self.0.preview()
    }

    /// Each tool parses only its own project records.
    fn records(
        &self,
        b: &mut Builder,
        folder: &Found,
        databases: &mut ProjectDatabases,
    ) -> super::Records {
        self.0.records(b, &folder.home, databases)
    }

    /// Passes the directory the user chose only to tools that support temporary projects, then
    /// builds the report in registration order.
    fn read(
        &self,
        b: &mut Builder,
        heading: ToolHeading,
        folders: Vec<super::ProjectSetup>,
        preview: Option<&PreviewDirectory>,
        evidence: &mut ToolInstallation,
    ) -> Tool {
        report::tool(
            self.0,
            b,
            heading,
            folders,
            preview.filter(|_| self.0.preview()),
            evidence,
        )
    }
}

/// Keeps default, custom and manually authorized directories separate for the same tool.
fn discover(
    roots: &Roots,
    rules: &dyn FileRules,
    evidence: &ToolInstallation,
) -> (ToolHeading, Vec<Found>) {
    let item = rules.info();
    let id = ToolId { code: item.code };
    let (custom, restricted) = rules.custom_home(roots).parts();
    let incomplete = evidence.restricted || restricted;
    let mut folders = Vec::<Found>::new();
    let default = roots.home.join(item.root);
    let candidates = custom
        .into_iter()
        .chain([default.clone()])
        .map(|p| (p, SetupHow::Default))
        .chain(
            roots
                .added
                .iter()
                .filter(|dir| rules.recognizes(dir))
                .map(|p| (p.clone(), SetupHow::Added)),
        );
    for (home, how) in candidates {
        if paths::real_dir(&home).is_some() && !folders.iter().any(|f| same_folder(&f.home, &home))
        {
            folders.push(Found { home, how });
        }
    }
    let status = if evidence.installed {
        ToolStatus::Installed
    } else if evidence.has_configuration || !folders.is_empty() {
        ToolStatus::ConfigurationOnly
    } else if incomplete {
        ToolStatus::Unreadable
    } else {
        ToolStatus::NotFound
    };
    if folders.is_empty() {
        folders.push(Found {
            home: default,
            how: SetupHow::Default,
        });
    }
    (
        ToolHeading {
            id,
            version: evidence.version.clone(),
            status,
        },
        folders,
    )
}

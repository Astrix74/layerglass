//! Scans and preferences share this static registry. Each tool first supplies installation evidence
//! and candidate directories. Reading starts after the progress callback returns and project access
//! is reauthorized. No file handles persist between phases.
/// Sources and reading rules for Antigravity CLI.
mod antigravity;
/// Dedicated configuration and plugin readers.
mod claude;
/// Independent configuration layers and project reader.
mod codex;
/// Which page the documentation button opens.
mod docs;
/// Tools that register configuration by file share a workflow for discovering directories, reading
/// sources and building reports.
mod file_tool;
/// Fixed tool identities and installation policies.
mod info;
/// Sources and reading rules for Kimi Code.
mod kimi;
/// Sources and reading rules for OpenClaw.
mod openclaw;
/// Sources and reading rules for OpenCode.
mod opencode;
/// Catalogs for each tool.
mod texts;
/// Sources and reading rules for ZCode.
mod zcode;

use crate::{
    PreviewDirectory, Roots,
    agents::{AgentCommand, LoginMethod},
    format::json::Node,
    model::{Bilingual, FileRole, KindId, Tool, ToolHeading, ToolId, ToolInstallation},
    reading::{Builder, setups::Found},
    sessions::{SessionFormat, database::ProjectDatabases},
    sources::{ConfiguredPath, Masker},
};
pub use docs::{all_files_docs, is_registered_docs, item_docs, kind_docs, kind_info};
pub(crate) use file_tool::FileRules;
use file_tool::FileTool;
pub use info::{CheckedPlace, KindPlace, checked_places, kind_place};
pub(crate) use info::{ClientPreference, DocsPage, Place, Texts, ToolInfo};
use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
};
pub use texts::{field_sentence, hook_events, setting_sentence, setting_topics};

/// A project record saved in a user setup. The `used` flag can be set without a timestamp. A trust
/// entry alone doesn't establish use.
#[derive(Default)]
pub(crate) struct ProjectRecord {
    pub used: bool,
    pub last_used: Option<u64>,
    pub trust: Option<bool>,
    /// Additional directories registered for the project. Their skills also load. Only Kimi Code
    /// currently records these directories.
    pub additional_dirs: Vec<String>,
    /// A project explicitly created in Kimi Code instead of automatically recorded when opening a
    /// directory. It skips additional directories from the legacy `local.toml`.
    pub managed: bool,
}

/// Each setup organizes its own projects by their recorded paths.
pub(crate) type Records = BTreeMap<PathBuf, ProjectRecord>;

/// Converts milliseconds to the seconds used by the project inventory and keeps only the latest
/// activity for each directory.
fn used_project(records: &mut Records, path: PathBuf, millis: i64) {
    if !path.is_absolute() {
        return;
    }
    let path = if crate::fs::paths::has_parent_component(&path) {
        let normalized = crate::fs::paths::normalize(&path);
        if !crate::fs::paths::same_parent_resolution(&path, &normalized) {
            return;
        }
        normalized
    } else {
        path
    };
    let record = records.entry(path).or_default();
    record.used = true;
    if millis > 0 {
        record.last_used = record.last_used.max(Some((millis as u64) / 1000));
    }
}

/// A user setup and the projects it needs to check. Each record retains its own usage and trust
/// status. Entry points are checked against resolved directories.
pub(crate) struct ProjectSetup {
    pub folder: Found,
    pub records: Records,
    pub projects: BTreeMap<PathBuf, PathBuf>,
}

/// Reads project records from the configuration directory. Rejects links that lead outside the
/// directory and files that change during the read.
fn project_file<T: serde::de::DeserializeOwned>(home: &Path, name: &str) -> Option<T> {
    let path = crate::fs::paths::real_dir(home)?.join(name);
    if crate::fs::paths::real_file(&path)? != path {
        return None;
    }
    let (data, stamp) = crate::sources::text::bytes(&path).ok()?;
    if stamp.real != path {
        return None;
    }
    serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data)).ok()
}

/// A key to highlight in the full file, with its location, meaning and the row that opens when
/// clicked.
pub(crate) struct Label {
    /// The key name's byte range in the file, including quotes.
    pub at: Range<usize>,
    /// The setting key's path or keyboard shortcut's action, with secrets masked as in the file
    /// contents.
    pub key: Option<String>,
    /// The description from the documentation, or `None` if the key isn't listed.
    pub note: Option<&'static Bilingual>,
    /// ID of the item to open on click. Clicking does nothing if the report has no such item, as
    /// with parent keys and shortcuts overridden later.
    pub item: String,
}

/// The scanner dispatches reads by tool. Each reader controls the order of reads and the state
/// shared across configuration directories.
pub(crate) trait ToolAdapter: Sync {
    /// Fixed identity, installation locations, documentation and loading policy. These must never
    /// come from configuration file contents.
    fn info(&self) -> &'static ToolInfo;

    /// How to read sessions saved by this tool. With `None`, the interface explains that reading
    /// sessions isn't supported yet. There's no default, so each new tool must specify this
    /// explicitly.
    fn sessions(&self) -> Option<&'static dyn SessionFormat>;

    /// How to run a single task with this tool. With `None`, the interface explains that running
    /// tasks isn't supported yet. There's no default, so each new tool must specify this
    /// explicitly.
    fn agent(&self) -> Option<&'static dyn AgentCommand>;

    /// Criteria the folder picker and subsequent scans share for recognizing configuration
    /// directories.
    fn recognizes(&self, folder: &Path) -> bool;

    /// Checks only project entry points unique to the tool. Shared files don't count as
    /// installation evidence.
    fn project_marker(&self, roots: &Roots, dir: &Path) -> bool {
        self.project_directory().is_some_and(|name| {
            let path = dir.join(name);
            crate::fs::paths::real_dir(&path).is_some()
                && !crate::reading::setups::same_folder(&path, &roots.home.join(name))
        })
    }

    /// Checks only filenames unique to the tool and excludes shared instructions.
    fn has_project_file(&self, dir: &Path) -> bool {
        self.info()
            .project_files
            .iter()
            .any(|name| crate::fs::paths::real_file(&dir.join(name)).is_some())
    }

    /// Lists a project as an entry point only if it has a configuration file or directory unique to
    /// this tool.
    fn has_project_entry(&self, roots: &Roots, dir: &Path) -> bool {
        self.has_project_file(dir) || self.project_marker(roots, dir)
    }

    /// The configuration root specified by the environment. Flags a gap if access is restricted and
    /// uses the inventory default if no root is specified.
    fn custom_home(&self, roots: &Roots) -> ConfiguredPath;

    /// Additional filenames to watch in manually added configuration roots. Tools that check only
    /// their own entry points use the fixed markers.
    fn own_files(&self) -> &'static [&'static str] {
        &[]
    }

    /// Documentation and clickable setting rows for a file role. Each tool annotates only the roles
    /// it handles.
    fn labels(&self, _role: FileRole, _key: &str, _node: &Node, _mask: &Masker<'_>) -> Vec<Label> {
        Vec::new()
    }

    /// Interprets imports according to the selected tool. Without a selected tool, keeps the
    /// default interpretation for the original file role.
    fn markdown_imports(&self, _role: Option<FileRole>, explicit: bool) -> bool {
        !explicit
    }

    /// Allows a heading to be rebuilt separately only for kinds that don't affect projects,
    /// precedence or budgets.
    fn refresh_heading(&self, _kinds: &[KindId]) -> bool {
        false
    }

    /// Discovers all directories after client selection. Tools with dedicated readers can interpret
    /// versions and status themselves.
    fn homes(&self, roots: &Roots, evidence: &ToolInstallation) -> (ToolHeading, Vec<Found>);

    /// Whether the tool stores projects in a separate database outside user configuration.
    fn has_project_database(&self, _roots: &Roots) -> bool {
        false
    }

    /// Lists the projects recorded by each setup before each tool checks the entire inventory.
    fn records(&self, b: &mut Builder, folder: &Found, databases: &mut ProjectDatabases)
    -> Records;

    /// Tools that read only agent workspaces skip the project inventory.
    fn supports_projects(&self) -> bool {
        true
    }

    /// Tools whose project entry point shares the user configuration directory's name must also
    /// exclude links back to user configuration.
    fn project_directory(&self) -> Option<&'static str> {
        None
    }

    /// Checks each known directory once. Without an entry point, only the tool's own record can
    /// qualify a project for inclusion.
    fn select_projects(
        &self,
        b: &mut Builder,
        setups: &mut [ProjectSetup],
        projects: &BTreeMap<PathBuf, PathBuf>,
    ) {
        let info = self.info();
        let names: Vec<_> = info
            .project_files
            .iter()
            .copied()
            .chain(self.project_directory())
            .chain(info.places.iter().filter_map(|place| place.project))
            .filter_map(|path| path.split('/').next())
            .collect();
        for (path, real) in projects {
            let personal = self.project_directory().is_some_and(|name| {
                let folder = real.join(name);
                setups
                    .iter()
                    .any(|setup| crate::reading::setups::same_folder(&folder, &setup.folder.home))
            });
            let entry = if personal {
                self.has_project_file(real)
            } else {
                self.has_project_entry(b.roots(), real)
            };
            if !entry {
                b.watch_pinned(|b| b.watch_names(real.clone(), &names));
            }
            for setup in &mut *setups {
                if entry || setup.records.contains_key(path) {
                    setup.projects.insert(path.clone(), real.clone());
                }
            }
        }
    }

    /// Builds the tool report from directories, project access and installation records from the
    /// same scan. Registers sources and watches in the shared index.
    fn read(
        &self,
        b: &mut Builder,
        heading: ToolHeading,
        folders: Vec<ProjectSetup>,
        preview: Option<&PreviewDirectory>,
        evidence: &mut ToolInstallation,
    ) -> Tool;
}

/// Each tool appears here exactly once. Registration order determines the order of startup
/// callbacks, reports and client selection.
static TOOLS: &[&dyn ToolAdapter] = &[
    &claude::ClaudeCode,
    &codex::Codex,
    &FileTool(&opencode::OpenCode),
    &FileTool(&zcode::ZCode),
    &FileTool(&kimi::KimiCode),
    &FileTool(&openclaw::OpenClaw),
    &FileTool(&antigravity::AntigravityCli),
    #[cfg(test)]
    &FileTool(&crate::sample_adapter::Sample),
];

/// The order shared by scans and preferences.
pub(crate) fn registry() -> impl Iterator<Item = &'static dyn ToolAdapter> {
    TOOLS.iter().copied()
}

impl ToolId {
    /// Lists tools in adapter registration order.
    pub fn supported() -> impl Iterator<Item = Self> {
        registry().map(|a| Self {
            code: a.info().code,
        })
    }

    /// Returns only descriptions built into the app.
    pub fn descriptor(self) -> Option<&'static crate::tools::ToolInfo> {
        registry()
            .map(ToolAdapter::info)
            .find(|item| item.code == self.code)
    }
}

impl TryFrom<String> for ToolId {
    /// A fixed error message for an unregistered tool name.
    type Error = &'static str;

    /// Looks up the tool ID by its persisted name.
    fn try_from(name: String) -> Result<Self, Self::Error> {
        registry()
            .map(ToolAdapter::info)
            .find(|i| i.key == name)
            .map(|item| Self { code: item.code })
            .ok_or("unknown tool")
    }
}

impl From<ToolId> for String {
    /// Converts a tool ID to the persisted name in the registry. Returns an empty string for an
    /// unregistered ID.
    fn from(id: ToolId) -> String {
        id.descriptor().map_or("", |item| item.key).to_owned()
    }
}

/// The tool's product name. Both languages use the same name without translation.
pub fn tool_name(tool: ToolId) -> &'static str {
    tool.descriptor().map_or("", |item| item.name)
}

/// Whether Layerglass can read this tool's sessions.
pub fn reads_sessions(tool: ToolId) -> bool {
    sessions_of(tool).is_some()
}

/// Whether this tool can perform reviews and edits.
pub fn runs_agent(tool: ToolId) -> bool {
    agent_of(tool).is_some()
}

/// Looks up the current tool's sign-in method. Unregistered tools have no sign-in hint.
pub fn agent_login(tool: ToolId) -> Option<LoginMethod> {
    agent_of(tool).map(AgentCommand::login)
}

/// The command for a single run of this tool.
pub(crate) fn agent_of(tool: ToolId) -> Option<&'static dyn AgentCommand> {
    registry()
        .find(|adapter| adapter.info().code == tool.code)?
        .agent()
}

/// How to read this tool's sessions.
pub(crate) fn sessions_of(tool: ToolId) -> Option<&'static dyn SessionFormat> {
    registry()
        .find(|adapter| adapter.info().code == tool.code)?
        .sessions()
}

/// Checks whether a folder contains configuration for a tool Layerglass can read. The app interface
/// checks before adding a folder so it can reject one selected by mistake.
pub fn is_tool_folder(folder: &Path) -> bool {
    registry().any(|adapter| adapter.recognizes(folder))
}

#[cfg(test)]
#[path = "../../tests/unit/tools/instruction_patterns.rs"]
mod instruction_patterns;

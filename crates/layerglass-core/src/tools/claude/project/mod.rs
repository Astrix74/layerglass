//! Checks `projects` in Claude Code's global configuration, directories with session records, and
//! Claude Code entries in directories recorded by other tools. Reads only fixed, documented
//! locations without walking the entire project directory.
//!
//! After reading all kinds in a setup, `setup` in `tools/claude/mod.rs` calls `all` and stores the
//! result in `Setup.projects`. This module identifies projects and determines their trust status.
//! The reader in `kinds.rs` collects each project's additions, and `rules::effective_kinds`
//! combines them with the setup. All tools identify projects using the same path rules in ids.
//!
//! See "Project allow rules and workspace trust" in <https://code.claude.com/docs/en/permissions>
//! and <https://code.claude.com/docs/en/claude-directory>.

/// Reads the project's own additions by kind.
mod kinds;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::plugins::Registry;
use super::sessions;
use super::settings::Files;
use crate::format::json::{self, Json, Node};
use crate::fs::paths::Roots;
use crate::model::ids::project_id;
use crate::model::{Kind, Project, SetupFile};
use crate::reading::Builder;
use crate::sources::project_name;
use crate::sources::repo;
use crate::tools::{ProjectRecord, Records};
use kinds::project;

/// Global settings and components the project reader needs.
pub(super) struct Shared<'a> {
    /// The Claude Code version used to check plugin compatibility.
    pub version: Option<&'a str>,
    pub home: &'a Path,
    pub files: &'a Files,
    /// The personal page's file list. The project omits files it reads the same way.
    pub read: &'a [SetupFile],
    pub registry: &'a Registry,
    /// The setup's skills, used to resolve name conflicts and preload skills for subagents.
    pub skills: &'a Kind,
    /// The setup's subagents, used to resolve matching project definitions and their front matter
    /// hooks.
    pub agents: &'a Kind,
    /// The setup's output styles, which may include the style the project selects.
    pub styles: &'a Kind,
    /// The setup's MCP servers, used to check for name conflicts and servers disabled in the
    /// project.
    pub mcp: &'a Kind,
    /// The setup's hooks, which project settings can disable.
    pub hooks: &'a Kind,
    /// The tool page's original settings rows. The project settings table uses them to list all
    /// sources.
    pub settings: &'a Kind,
    /// Instructions on the tool page. Project exclusions can change whether these items apply.
    pub memory: &'a super::memory::Selection,
}

/// Records for the same project are independent. Even a trusted project may lack approval for
/// external instructions.
struct Record {
    /// The original key in the projects object. MCP and other configuration lookups use this key.
    name: String,
    /// Either the last session ID in the global file or a main session record confirms use of this
    /// directory.
    used: bool,
    /// The session file's modification time. A project that has moved can still appear while its
    /// records remain.
    last_used: Option<u64>,
    /// Isolated comparisons of InstructionsLoaded events in Claude Code 2.1.345 show that only an
    /// explicit boolean true approves external imports.
    external_approved: Option<bool>,
}

/// Registers the global file first so the settings page can reuse its ID and parsed JSON. Then adds
/// directories known only from session records.
pub(super) fn records(b: &mut Builder, folder: &crate::reading::setups::Found) -> Records {
    let roots = b.roots();
    let global = super::global_path(roots, folder);
    let id = crate::fs::paths::real_file(&global).map(|_| b.file(&global));
    b.take_touched();
    let records = recorded(roots, id.as_deref(), b);
    let accepted = trusted(&records);
    let sessions = sessions::opened_folders(&folder.home);
    let mut result = Records::new();
    for (dir, trust, record) in &records {
        let trust = if record.used || *trust == Some(true) || roots.home.starts_with(dir) {
            *trust
        } else {
            trust_of(roots, dir, *trust, &accepted).shown
        };
        result.insert(
            dir.clone(),
            ProjectRecord {
                used: record.used,
                last_used: sessions.fallback(dir),
                trust,
                ..Default::default()
            },
        );
    }
    for (dir, time) in sessions.opened {
        if roots.home.starts_with(&dir) {
            continue;
        }
        let project = result.entry(dir.clone()).or_insert_with(|| ProjectRecord {
            trust: trust_of(roots, &dir, None, &accepted).shown,
            ..Default::default()
        });
        project.used = true;
        project.last_used = time;
    }
    result
}

/// Reads projects in file order. Trust and approval for external imports are separate records.
fn recorded(
    roots: &Roots,
    global: Option<&str>,
    b: &Builder,
) -> Vec<(PathBuf, Option<bool>, Record)> {
    let opened = global.and_then(|id| b.open(id));
    let read = opened.as_ref().and_then(|value| value.json());
    let list = read
        .as_ref()
        .and_then(|value| value.node.get("projects"))
        .and_then(Node::members)
        .unwrap_or_default();
    // Trust can be inherited. Approval comes only from the current directory's own record.
    let mut recorded: Vec<(PathBuf, Option<bool>, Record)> = json::last_members(list)
        .into_iter()
        .map(|m| {
            // The `true` or `false` value of `hasTrustDialogAccepted`, or `None` if absent.
            let trust = match m.value.get("hasTrustDialogAccepted").map(|n| &n.value) {
                Some(Json::Bool(accepted)) => Some(*accepted),
                _ => None,
            };
            // Claude Code records the last session ID when a session has run in this directory.
            // This field is undocumented but appeared in all 40 records across two setups on this
            // Mac.
            let used = m
                .value
                .get("lastSessionId")
                .and_then(Node::as_str)
                .is_some_and(|id| !id.is_empty());
            // Native load events establish only that true means approval. A value of false doesn't
            // establish that the user chose to deny access in a dialog.
            let external_approved = match m
                .value
                .get("hasClaudeMdExternalIncludesApproved")
                .map(|n| &n.value)
            {
                Some(Json::Bool(approved)) => Some(*approved),
                _ => None,
            };
            (
                // Derive session and memory directories from this path. Keep the original JSON key
                // for MCP lookups.
                Path::new(&m.name).components().collect::<PathBuf>(),
                trust,
                Record {
                    name: m.name.clone(),
                    used,
                    last_used: None,
                    external_approved,
                },
            )
        })
        // Skip the entire home folder entry. Its `.claude` directory is the setup itself, and trust
        // for the home folder lasts only one session (see "Project allow rules and workspace trust"
        // in permissions).
        .filter(|(dir, ..)| dir.is_absolute() && *dir != roots.home)
        .collect();
    // For alternate spellings of the same path, keep the last complete record. Never combine trust
    // from one record with import approval from another.
    let mut seen = HashSet::new();
    recorded.reverse();
    recorded.retain(|(dir, ..)| seen.insert(dir.clone()));
    recorded.reverse();
    recorded
}

/// Trust can come from an ancestor directory or the repository root.
fn trusted(recorded: &[(PathBuf, Option<bool>, Record)]) -> HashSet<&Path> {
    recorded
        .iter()
        .filter(|(_, trust, _)| *trust == Some(true))
        .map(|(dir, ..)| dir.as_path())
        .collect()
}

/// Applies the appropriate trust rules to projects from Claude Code's records, directories
/// temporarily opened for preview, and projects discovered by other tools.
pub(super) fn all(
    roots: &Roots,
    shared: &Shared,
    b: &mut Builder,
    records: &Records,
    projects: &std::collections::BTreeMap<PathBuf, PathBuf>,
) -> Vec<Project> {
    let mut recorded = recorded(roots, shared.files.global.as_deref(), b);
    for (dir, _, record) in &mut recorded {
        if let Some(entry) = records.get(dir) {
            record.used = entry.used;
            record.last_used = entry.last_used;
        }
    }
    let accepted = trusted(&recorded);
    let seen: HashSet<_> = recorded.iter().map(|(dir, ..)| dir.as_path()).collect();
    let mut out = Vec::new();
    for (dir, trust, record) in &recorded {
        if roots.home.starts_with(dir) {
            continue;
        }
        let trust = trust_of(roots, dir, *trust, &accepted);
        out.push(project(roots, dir, trust, record, shared, b));
    }
    let preview = b.preview.clone();
    for path in preview
        .iter()
        .chain(projects.keys())
        .filter(|p| !seen.contains(p.as_path()))
    {
        let entry = records.get(path);
        let record = Record {
            name: path.to_string_lossy().into_owned(),
            used: entry.is_some_and(|r| r.used),
            last_used: entry.and_then(|r| r.last_used),
            external_approved: None,
        };
        let trust = trust_of(roots, path, None, &accepted);
        out.push(project(roots, path, trust, &record, shared, b));
    }
    // Once project reads finish, `$CLAUDE_PROJECT_DIR` in commands no longer refers to a project.
    b.project_dir = None;
    out
}

/// Determines whether project `dir` is trusted. Trust recorded at the repository root covers the
/// whole repository. Worktrees use the main checkout's root. Outside a repository, trust applies to
/// the folder where the user accepted it and its descendants (see "Project allow rules and
/// workspace trust" in permissions). The project's own record is `recorded`, and `accepted`
/// contains all folders the user has trusted.
///
/// Outside a repository, a folder covered only by an ancestor's trust can use hooks and `env`. The
/// shared project settings for `permissions.allow`, `additionalDirectories`, and approval of
/// `.mcp.json` servers must wait until the folder itself is trusted (see "What runs before you
/// trust a folder" on the same page). The interface displays `shown`, while `own` indicates trust
/// for the folder itself. We assume a repository subfolder's own trust record also counts. The
/// documentation describes trust at the root but leaves subfolder records unspecified.
fn trust_of(roots: &Roots, dir: &Path, recorded: Option<bool>, accepted: &HashSet<&Path>) -> Trust {
    let (covered, own) = match repo::of(roots, dir) {
        Some(repo) => {
            let root =
                accepted.contains(repo.root.as_path()) || accepted.contains(repo.main.as_path());
            let inherited = accepted
                .iter()
                .any(|folder| folder.starts_with(&repo.root) && dir.starts_with(folder));
            (root || inherited, root || recorded == Some(true))
        }
        None => (
            // Compare paths directly to identify ancestors in trust records. No disk lookup is
            // needed.
            accepted.iter().any(|folder| dir.starts_with(folder)),
            recorded == Some(true),
        ),
    };
    Trust {
        shown: if covered { Some(true) } else { recorded },
        own,
    }
}

/// Trust for one Claude Code project. See [`trust_of`].
#[derive(Clone, Copy)]
pub(crate) struct Trust {
    /// The trust status shown in the interface. A folder may have direct or inherited trust, an
    /// explicit record of no trust, or no record.
    pub(crate) shown: Option<bool>,
    /// The folder itself is trusted, so shared project settings can grant permissions and approve
    /// servers in `.mcp.json`.
    pub(crate) own: bool,
}

impl Trust {
    /// Whether trust covers this folder directly or through an ancestor. Claude Code checks whether
    /// Git tracks the local `settings.local.json` file only once trust covers the folder. It uses
    /// untracked files as usual. Without trust, local settings wait just like shared project
    /// settings (see "When your local settings file needs trust" in permissions). This check
    /// supplies trust coverage for the working directory. The checks in settings/local_trust still
    /// evaluate Git tracking and symbolic links for each local file.
    pub(crate) fn covered(self) -> bool {
        self.shown == Some(true)
    }
}

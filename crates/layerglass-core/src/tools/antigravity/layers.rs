//! Directories Antigravity CLI reads and their precedence when names match. Personal settings live
//! in `~/.gemini/antigravity-cli`, customizations shared with the app in `~/.gemini/config`, and
//! project customizations in `.agents` at each directory level. See
//! <https://antigravity.google/docs/customization-discovery/>.
use crate::Roots;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, repository};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Names for the project customization directory. The first is recommended and the others are
/// aliases.
pub(super) const FOLDERS: [&str; 4] = [".agents", ".agent", "_agents", "_agent"];

/// The customization directory shared with the app, relative to the home folder.
pub(super) const SHARED: &str = ".gemini/config";

const REPOSITORY: &str = ".gemini/config.json";

const PERSONAL: &str = "personal_customization_dir";

/// Later source tiers take precedence. Within the same scope, standard directories take precedence
/// over items listed in manifests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tier {
    /// The `~/.agents/skills` directory contains only skills.
    Common,
    GlobalListed,
    /// Standard directories under `~/.gemini/config`.
    Global,
    WorkspaceListed,
    /// Standard directories at each level of the project.
    Workspace,
    Personal,
    /// Skill directories read only by the CLI. Manifest `exclude` filters have no effect on them.
    CliOnly,
}

impl Tier {
    /// Returns the source tier for items listed by a manifest in this tier.
    pub(super) fn listed(self) -> Self {
        match self {
            Self::Global => Self::GlobalListed,
            Self::Workspace => Self::WorkspaceListed,
            other => other,
        }
    }

    /// Indicates whether this content comes from the project and therefore requires the user to
    /// trust the directory first.
    pub(super) fn in_project(self) -> bool {
        matches!(
            self,
            Self::Workspace | Self::WorkspaceListed | Self::Personal
        )
    }
}

/// The directory levels of the current project.
pub(super) struct Project {
    pub current: PathBuf,
    /// The repository root, or the open directory if there's no repository.
    pub root: PathBuf,
    /// Directories from the repository root to the open directory, farthest first.
    pub chain: Vec<PathBuf>,
}

impl Project {
    /// Finds the repository root from the open directory, recognizing both Git and Jujutsu
    /// repositories.
    pub(super) fn new(roots: &Roots, current: &Path) -> Self {
        let root = repository(roots, current, true);
        let mut chain: Vec<PathBuf> = current
            .ancestors()
            .take_while(|dir| dir.starts_with(&root))
            .map(Path::to_path_buf)
            .collect();
        chain.reverse();
        Self {
            current: current.to_path_buf(),
            root,
            chain,
        }
    }

    /// Determines whether a directory belongs to the open directory's scope or a parent scope.
    pub(super) fn scope(&self, dir: &Path) -> Scope {
        if dir.starts_with(&self.current) {
            Scope::Project
        } else {
            Scope::Parent
        }
    }

    /// Checks for content unique to Antigravity. Skills in `.agents` and `AGENTS.md` are shared by
    /// several tools and don't count.
    pub(super) fn marked(&self) -> bool {
        const FILES: [&str; 7] = [
            "agents.json",
            "hooks.json",
            "mcp_config.json",
            "plugins.json",
            "rules.json",
            "skills.json",
            "workflows.json",
        ];
        self.chain.iter().any(|dir| {
            FOLDERS.iter().any(|folder| {
                let folder = dir.join(folder);
                FILES
                    .iter()
                    .any(|name| paths::real_file(&folder.join(name)).is_some())
            })
        }) || paths::real_file(&self.root.join(REPOSITORY)).is_some()
    }
}

/// Reads the per-user directory from repository settings and returns its location. Substitutes the
/// current username for `{user}`. Requires the directory to be inside the repository and explains
/// why other forms can't be used.
pub(super) fn personal(scan: &mut Discovery<'_>, project: &Project) -> Option<PathBuf> {
    scan.layer(project.scope(&project.root), project.root.clone());
    let file = scan.catalog.files.len();
    scan.file(REPOSITORY, Category::Settings);
    if scan.catalog.files.get(file)?.problem.is_some() {
        return None;
    }
    let doc = scan.json(file)?;
    let mut found = None;
    for (key, value) in doc.data.as_object().into_iter().flatten() {
        let location = doc.at(&[key]);
        let mut fact = Fact::new(
            Category::Settings,
            key,
            State::Declared,
            Reason::LoadingNotChecked,
            location,
        );
        if key == PERSONAL {
            let (state, reason) = match locate(scan, project, value) {
                Ok(dir) => {
                    found = Some(dir);
                    (State::Selected, Reason::DeclaredHere)
                }
                Err((state, reason)) => (state, reason),
            };
            fact.set(state, reason, None);
        }
        scan.record(file, fact);
    }
    found
}

/// The personal directory's location or the reason it can't be used.
fn locate(
    scan: &mut Discovery<'_>,
    project: &Project,
    value: &Value,
) -> Result<PathBuf, (State, Reason)> {
    let written = value
        .as_str()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .ok_or((State::Invalid, Reason::InvalidDeclaration))?;
    let user = scan.roots.user_name.clone();
    let name = match (written.contains("{user}"), user) {
        (false, _) => written.to_owned(),
        (true, Some(user)) => written.replace("{user}", &user),
        // Don't guess the directory if the username is unknown.
        (true, None) => {
            scan.catalog.incomplete = true;
            return Err((State::Unconfirmed, Reason::RuntimeRequired));
        }
    };
    let dir = scan.roots.resolve(&name, &project.root);
    if dir == project.root || !dir.starts_with(&project.root) {
        return Err((State::Unconfirmed, Reason::OutsideScope));
    }
    if paths::missing(&dir) {
        // The current user's directory doesn't exist yet.
        return Err((State::Unconfirmed, Reason::IncompleteSource));
    }
    Ok(dir)
}

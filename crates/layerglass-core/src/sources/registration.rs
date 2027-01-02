//! Registers fixed configuration and extension entries in the directory index. Resolves dynamic
//! references only within existing grants and rechecks file contents against the registered object.
use super::{Discovery, ENTRY_LIMIT, ReferenceProblem, Registered, SourceFile};
use crate::model::declaration::{Category, Folder, Scope};
use crate::{fs::paths, sources::text};
use std::path::{Path, PathBuf};

/// A canonical path can't reveal whether other directories have entries for the same file. Checks
/// identity and link count using the actual handle.
pub(crate) fn single_link(stamp: &text::FileStamp) -> Result<(), ReferenceProblem> {
    let unavailable = |_| ReferenceProblem::Unavailable;
    let file = crate::fs::read_scope::open_regular(&stamp.real).map_err(unavailable)?;
    #[cfg(unix)]
    let (identity, links) = {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata().map_err(unavailable)?;
        ((m.dev(), m.ino()), m.nlink())
    };
    #[cfg(windows)]
    let (identity, links) = {
        let i = winapi_util::file::information(&file).map_err(unavailable)?;
        (
            (i.volume_serial_number(), i.file_index()),
            i.number_of_links(),
        )
    };
    if identity != stamp.identity() {
        Err(ReferenceProblem::Unavailable)
    } else if links != 1 {
        Err(ReferenceProblem::MultipleLinks)
    } else {
        Ok(())
    }
}

/// Imports and workspaces can neither open nor point to credentials, sessions, or memory.
pub(crate) fn private_path(path: &Path) -> bool {
    path.components().any(|p| {
        matches!(
            p.as_os_str()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "credentials"
                | "sessions"
                | "memory"
                | "auth-profiles.json"
                | "auth.json"
                | "credentials.json"
                | "memory.md"
                | "sessions.json"
                | "secrets.json"
        )
    })
}

pub(super) const SKILL: &str = "SKILL.md";

/// Prevents access to credentials, sessions, and private memory through other tools' extension
/// entries.
pub(crate) fn private(path: &Path) -> bool {
    text::sensitive(path) || private_path(path)
}

/// Checks an entry of this kind and the file it leads to. Skills can be named `memory` or
/// `credentials`, so the folder around the `SKILL.md` of a skill is exempt from the name check.
/// Skills without a folder of their own aren't.
fn private_entry(path: &Path, real: &Path, kind: Category) -> bool {
    let package = kind == Category::Skills && path.ends_with(SKILL);
    [path, real]
        .into_iter()
        .any(|file| match file.parent().and_then(Path::parent) {
            Some(above) if package && file.ends_with(SKILL) => {
                text::sensitive(file) || private_path(above)
            }
            _ => private(file),
        })
}

impl Registered {
    /// Also binds files named in commands to their current versions. Rechecks links and
    /// authorization when opening them.
    pub(crate) fn command(path: &Path, real: &Path) -> Option<Self> {
        if private(path) || private(real) {
            return None;
        }
        let stamp = text::stamp(path).filter(|stamp| stamp.real == real)?;
        single_link(&stamp).ok()?;
        Some(Self {
            path: path.to_owned(),
            root: real.parent()?.to_owned(),
            stamp,
            format: super::Format::ByExtension,
        })
    }
}

impl Discovery<'_> {
    /// Checks how far a link may lead from fixed entries and predefined extension trees. From the
    /// personal directory, it can reach any folder on this computer. From a project, it can reach
    /// the rest of that project.
    fn reaches(&self, real: &Path) -> bool {
        match self.scope {
            Scope::Personal | Scope::Compatibility => true,
            Scope::Project => self
                .project
                .is_some_and(|project| real.starts_with(project)),
            _ => false,
        }
    }

    /// Rechecks the configuration root for each entry. Without `shared`, links stay within that
    /// root because import declarations can't grant new access. The parent layer accepts only the
    /// original path. Workspaces remain within their original boundaries.
    pub(super) fn boundary(
        &self,
        path: &Path,
        real: &Path,
        kind: Category,
        shared: bool,
    ) -> Result<PathBuf, ReferenceProblem> {
        let root = self.valid_root().ok_or(ReferenceProblem::OutsideScope)?;
        if !(real.starts_with(&root) || shared && self.reaches(real))
            || self.scope == Scope::Parent && path != real
        {
            return Err(ReferenceProblem::OutsideScope);
        }
        if private_entry(path, real, kind)
            || super::home_or_ancestor(&self.roots.home, real)
            || root != self.root && super::home_or_ancestor(&self.roots.home, &root)
        {
            return Err(ReferenceProblem::Unavailable);
        }
        Ok(root)
    }

    /// Each tool's allow list supplies the fixed entries.
    pub(crate) fn fixed(
        &mut self,
        path: PathBuf,
        kind: Category,
        shadowed: Option<String>,
    ) -> Option<String> {
        self.entry(path, kind, shadowed, true)
    }

    /// Registers dynamic imports only under the original configuration root.
    pub(crate) fn register(
        &mut self,
        path: PathBuf,
        kind: Category,
        shadowed: Option<String>,
    ) -> Option<String> {
        self.entry(path, kind, shadowed, false)
    }

    /// Binds a verified entry to a unique file. Missing optional files produce no items.
    pub(super) fn entry(
        &mut self,
        path: PathBuf,
        kind: Category,
        shadowed: Option<String>,
        shared: bool,
    ) -> Option<String> {
        if self.catalog.watched.len() < ENTRY_LIMIT {
            self.catalog.watched.push(path.clone());
        }
        let result = match paths::reference_file(&path) {
            Err((ReferenceProblem::Missing, _)) => return None,
            Err((problem, _)) => Err(problem),
            Ok(real) => self.boundary(&path, &real, kind, shared).and_then(|root| {
                Ok(Registered {
                    root,
                    path: path.clone(),
                    stamp: self.observed.file(&path, &real)?,
                    format: (self.format)(kind, &path),
                })
            }),
        };
        self.store(path, kind, shadowed, result)
    }

    /// Registers the original entry even on failure, without granting read access or revealing
    /// out-of-scope targets.
    pub(super) fn store(
        &mut self,
        path: PathBuf,
        kind: Category,
        shadowed_by: Option<String>,
        result: Result<Registered, ReferenceProblem>,
    ) -> Option<String> {
        if self.catalog.files.len() >= ENTRY_LIMIT {
            self.catalog.incomplete = true;
            return None;
        }
        let problem = result.as_ref().err().copied();
        let real = result.as_ref().ok().map(|reg| reg.stamp.real.clone());
        let target = real
            .as_ref()
            .filter(|real| **real != path)
            .map(|real| self.roots.display(real));
        self.catalog.incomplete |= problem.is_some();
        let display = self.roots.display(&path);
        self.catalog.files.push(SourceFile {
            kind,
            scope: self.scope,
            path: display.clone(),
            target,
            folder: None,
            plugin_root: None,
            plugin_data: None,
            linked: false,
            description: None,
            problem,
            shadowed_by,
            declared_by: None,
            quiet: false,
            position: None,
            facts: vec![],
        });
        let parent = path.parent().map(Path::to_owned);
        self.catalog.paths.push(path);
        self.catalog.registry.push(result.ok());
        if let Some(parent) = parent {
            self.place(self.catalog.files.len() - 1, &parent, false);
        }
        problem.is_none().then_some(display)
    }

    /// Records the file's directory and whether the file itself is a link. For scanned files
    /// (`scanned`), `folder` is the directory scanned. For individually registered files, it's the
    /// containing directory. Manifests and configuration files such as `skills.json` registered
    /// individually group their items by file instead of by directory.
    pub(super) fn place(&mut self, index: usize, folder: &Path, scanned: bool) {
        let path = &self.catalog.paths[index];
        let real = paths::real_dir(folder);
        let own = match (&self.catalog.registry[index], path.strip_prefix(folder)) {
            (Some(reg), Ok(rest)) => real
                .as_ref()
                .is_some_and(|dir| dir.join(rest) != reg.stamp.real),
            _ => false,
        };
        let markdown = path.extension().is_some_and(|ext| ext == "md");
        let shown = Folder {
            path: self.roots.display(folder),
            link_to: real
                .filter(|dir| dir != folder)
                .map(|dir| self.roots.display(&dir)),
        };
        let row = &mut self.catalog.files[index];
        row.linked = own;
        row.folder = (row.kind.is_file() && (markdown || scanned)).then_some(shown);
    }
}

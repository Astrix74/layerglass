//! Tool readers register sources here for the scanner to build reports. Reading the original text
//! requires rechecking the file's identity against its ID from this scan. Discovery never accesses
//! accounts, secret stores, sessions, or history. A configuration directory alone doesn't establish
//! that a tool is installed or that its settings take effect.
use crate::model::declaration::{Category, Scope};

/// Directories containing globally installed npm packages and their versions.
pub(crate) mod npm_globals;
/// Bounded plist parsing and deterministic JSON output.
mod plist;
/// Strict Base64 decoding for system preference strings.
mod preference_text;
/// Fixed system preference keys and a replaceable read-only interface.
pub(crate) mod preferences;
/// Identifies the Git repository containing a folder by reading only `.git`, without running git.
pub(crate) mod repo;
/// Read policies and identity checks for files on disk, property lists, and system preferences.
pub(crate) mod resource;
/// Reads and identifies local text. Limits the size parsed during a scan and retrieves the
/// requested section from the snapshot version when opening the source.
pub(crate) mod text;
/// Reads the tool's version from its installation without running it.
pub(crate) mod versions;

/// Extension entries discovered through registered sources.
pub(crate) mod references;
pub(crate) use references::{ConfiguredPath, named_path};
/// Links configuration decisions to sources only by file identity in this scan.
pub(crate) mod declarations;
/// Extracts configuration and declaration locations from parse trees for JSON and its variants.
pub(crate) mod json;
/// Masks secrets before copying text from files into reports.
mod masker;
/// A parsed text file and the `parse` function shared by counting, masking, and display.
mod parsed;
/// The project directory selected in the system dialog and the access the user granted.
mod project_grant;
pub(crate) use masker::Masker;
pub(crate) use parsed::{Loaded, parse, revision, structured};
pub use project_grant::PreviewDirectory;
pub(crate) use project_grant::{PreviewAccess, home_or_ancestor};
/// Disk lookup results shared across projects in a single scan.
mod observed;
pub(crate) use observed::Observed;
/// Symbolic link boundaries and identity checks for file and directory entries.
mod registration;
pub(crate) use registration::{private, private_link, private_path, single_link};
/// How each tool identifies extensions and chooses among those with the same name.
mod extensions;

/// Compares servers with the same name using tool-specific callbacks.
pub(crate) mod mcp;
/// Repository boundaries and source switching.
mod roots;
pub(crate) use roots::{enclosing_repository, project_name, repository};
/// Bounded traversal of extension directories.
pub(crate) mod tree;
pub(crate) use tree::TreeRules;

use crate::{Roots, fs::paths, model::ReferenceProblem};
pub(crate) use declarations::{At, Fact, SourceFile};
use std::path::PathBuf;

/// Limits directory entries per read. The interface flags incomplete coverage when the limit is
/// reached.
pub(crate) const ENTRY_LIMIT: usize = 4096;
/// Maximum nesting depth. Prevents dynamically growing directories from causing unbounded
/// recursion.
pub(crate) const MAX_DEPTH: usize = 8;

/// The syntax selected at file registration for both parsing and masking the body.
#[derive(Clone, Copy)]
pub(crate) enum Format {
    /// Determined by the file extension.
    ByExtension,
    /// Strict JSON. The tool skips one leading UTF-8 BOM when decoding.
    JsonIgnoringBom,
    /// Strict JSON. The tool treats an empty file as having no declarations.
    JsonOrBlank,
    /// The tool allows comments and trailing commas even with a `.json` extension.
    Jsonc,
    /// Allows comments and trailing commas. The tool treats an empty file as having no
    /// declarations.
    JsoncOrBlank,
    /// Both the main configuration and split files allow JSON5.
    Json5,
}

/// Determines a file's syntax from its kind and path.
pub(crate) type FormatOf<'a> = &'a dyn Fn(Category, &std::path::Path) -> Format;

/// Only files registered in this scan whose versions still match can be opened.
#[derive(Clone)]
pub(crate) struct Registered {
    /// Retains the original link path so a later check can reject a changed target.
    pub(crate) path: PathBuf,
    /// Relative references resolve from the original configuration root. External links don't
    /// extend the scope of authorized references.
    pub(crate) root: PathBuf,
    /// The file and version registered in this scan. The snapshot uses this identity without
    /// rereading the entire file for every declaration.
    pub(crate) stamp: text::FileStamp,
    /// Parsing and masking use the same format.
    format: Format,
}

impl Registered {
    /// Interprets the file using the syntax registered by the tool. Reads converted plists as
    /// strict JSON.
    fn lang(&self) -> crate::model::Lang {
        use crate::model::Lang;
        if self.plist() {
            return Lang::Json;
        }
        match self.format {
            Format::ByExtension => text::lang(&self.path),
            Format::JsonIgnoringBom | Format::JsonOrBlank => Lang::Json,
            Format::Jsonc | Format::JsoncOrBlank => Lang::Jsonc,
            Format::Json5 => Lang::Json5,
        }
    }

    /// Text and line numbers for a plist come from the converted JSON.
    fn plist(&self) -> bool {
        self.path.extension().is_some_and(|s| s == "plist")
    }

    /// Checks the target, file version, and hard link count before and after reading. Rules and the
    /// displayed body use the same representation.
    fn read(&self) -> Option<text::Read> {
        if !self.current() {
            return None;
        }
        let mut read = if self.plist() {
            plist::read(&self.path)
        } else {
            text::read_member(&self.path, &self.stamp.real)?
        };
        if matches!(
            self.format,
            Format::JsonIgnoringBom | Format::Jsonc | Format::JsoncOrBlank | Format::Json5
        ) && read.text.starts_with('\u{feff}')
        {
            read.text.remove(0);
        }
        (self.current() && read.stamp.as_ref() == Some(&self.stamp)).then_some(read)
    }

    /// Even a hard link added after registration can change the read boundary. Both body reads and
    /// rule evaluation must recheck it.
    pub(crate) fn current(&self) -> bool {
        self.stamp.is_current(&self.path) && registration::single_link(&self.stamp).is_ok()
    }
}

/// The client selected on this Mac. Absent without installation evidence. Rules can't assume a
/// launch entry point or version.
#[derive(Clone, Copy)]
pub(crate) struct Client<'a> {
    /// Desktop clients skip terminal-only settings.
    pub desktop: bool,
    /// The version verified at the installation location. Absent if verification fails.
    pub version: Option<&'a str>,
}

/// The index for one discovery pass, accessible only through that pass's file IDs.
pub(crate) struct Inventory {
    /// Full text read by the rules and the corresponding file versions, passed to the report at
    /// registration.
    pub(crate) reads: std::collections::HashMap<usize, text::Read>,
    /// Files registered in this scan, in the same order as the indexes below.
    pub files: Vec<SourceFile>,
    /// Some sources were restricted or the scan reached its budget.
    pub incomplete: bool,
    /// Registered versions corresponding one-to-one with the displayed information.
    pub(crate) registry: Vec<Option<Registered>>,
    /// Paths visible only to the core. Failed entries still have diagnostics and watch targets.
    pub(crate) paths: Vec<PathBuf>,
    /// Fixed file candidates. Creating a previously missing file also requires a refresh.
    pub(crate) watched: Vec<PathBuf>,
    /// Locations specified in the configuration that don't exist yet. The watcher waits for those
    /// names to appear.
    pub(crate) awaited: Vec<PathBuf>,
    /// Directories already scoped to a configuration kind.
    pub(crate) trees: Vec<PathBuf>,
    /// Nonrecursive instruction patterns need only changes to Markdown files in the current
    /// directory.
    pub(crate) markdown_dirs: Vec<PathBuf>,
}

impl Inventory {
    /// If the declaration provides no name, uses the entry folder name for directory-based skills
    /// and the filename for other items. This name is for list display only. It never comes from a
    /// link target or determines overrides by name.
    pub(crate) fn entry_name(&self, index: usize) -> String {
        let path = &self.paths[index];
        let entry = if path.ends_with("SKILL.md") {
            path.parent().unwrap_or(path)
        } else {
            path.as_path()
        };
        crate::redact::mask(&entry.file_name().unwrap_or_default().to_string_lossy())
    }

    /// Registers sources from one configuration directory. The tool's `collect` rules register
    /// candidates in native order and determine which take effect. The `format` callback specifies
    /// each file's syntax. Project reads stay within the real directory verified by the caller.
    /// Projects in the same scan share `observed`.
    pub(crate) fn collect(
        roots: &Roots,
        project: Option<&std::path::Path>,
        home: Option<&std::path::Path>,
        client: Option<Client<'_>>,
        format: FormatOf<'_>,
        observed: &mut Observed,
        collect: impl FnOnce(&mut Discovery<'_>),
    ) -> Self {
        let mut catalog = Self {
            reads: Default::default(),
            files: vec![],
            incomplete: false,
            registry: vec![],
            paths: vec![],
            watched: vec![],
            trees: vec![],
            awaited: vec![],
            markdown_dirs: vec![],
        };
        collect(&mut Discovery {
            roots,
            catalog: &mut catalog,
            observed,
            remaining: ENTRY_LIMIT,
            home,
            desktop: client.map(|client| client.desktop),
            version: client.and_then(|client| client.version),
            scope: Scope::Personal,
            root: roots.home.clone(),
            project,
            format,
            budget: 2 * crate::fs::read_scope::MAX_FILE_BYTES,
            remaining_facts: ENTRY_LIMIT,
        });
        catalog
    }
}

/// Accesses fixed directories and bounds traversal of extension directories within the current
/// scope.
pub(crate) struct Discovery<'a> {
    /// The configuration root for this scan. Compatibility sources and temporary projects require
    /// separate authorization.
    pub(crate) home: Option<&'a std::path::Path>,
    /// The verified client type. A launch entry point can't be inferred without installation
    /// evidence.
    pub(crate) desktop: Option<bool>,
    /// The version of the same client. Rules compare versions when older and newer releases read
    /// different files.
    pub(crate) version: Option<&'a str>,
    pub(crate) roots: &'a Roots,
    /// Files and coverage gaps for this scan.
    pub(crate) catalog: &'a mut Inventory,
    observed: &'a mut Observed,
    /// Remaining budget shared by all extension directories.
    pub(crate) remaining: usize,
    pub(crate) scope: Scope,
    /// Paths must stay within the current scope even through symbolic links.
    pub(crate) root: PathBuf,
    /// The project's real directory. Even hidden configuration directories must stay within it when
    /// resolving links.
    pub(crate) project: Option<&'a std::path::Path>,
    /// The tool's rules determine which syntax to use for each file.
    format: FormatOf<'a>,
    /// Byte budget shared by automatic parsing. The body is read on demand.
    budget: u64,
    /// Caps the number of items generated per scan so a single large file can't produce an
    /// unbounded number.
    remaining_facts: usize,
}

impl Discovery<'_> {
    /// A project's configuration root can also be redirected. Accepts only real directories that
    /// remain within the user's selection.
    fn valid_root(&self) -> Option<PathBuf> {
        let root = paths::real_dir(&self.root)?;
        if self.scope == Scope::Project && !root.starts_with(self.project?) {
            return None;
        }
        if matches!(
            self.scope,
            Scope::DefaultWorkspace | Scope::ConfiguredWorkspace | Scope::Parent
        ) && root != self.root
        {
            return None;
        }
        Some(root)
    }

    /// Registers a fixed source and returns the new record's position in this scan. Returns no ID
    /// if no record was added.
    pub(crate) fn register_file_index(&mut self, name: &str, kind: Category) -> Option<usize> {
        let index = self.catalog.files.len();
        self.file(name, kind);
        (self.catalog.files.len() > index).then_some(index)
    }

    /// Accepts only predefined entries. An absent candidate is normal and doesn't count as a
    /// discovered file.
    pub(crate) fn file(&mut self, relative: &str, kind: Category) -> Option<String> {
        if self.desktop == Some(true) && kind == Category::TerminalSettings {
            return None;
        }
        self.fixed(self.root.join(relative), kind, None)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/sources/policies.rs"]
mod policies;

//! Registers files Kimi Code reads and passes them to the rules in a fixed order. The user
//! directory comes first, followed by the administrator's system directory, trust records,
//! instructions, skills and agents, then plugins. Project paths start at the nearest Git repository
//! root or the current directory if there's no repository. See
//! <https://moonshotai.github.io/kimi-code/en/configuration/data-locations> and
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/profile/context.ts>.
use super::configs::Configs;
use super::configured;
use super::extensions::{Extensions, Tier};
use super::managed;
use super::mcp;
use super::plugins::{self, Plugins};
use super::policy::Policy;
use super::trust::{self, Trust};
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Scope},
};
use crate::sources::{Discovery, repository, text};
use std::path::{Path, PathBuf};

/// Instruction filenames to try in order within one directory. The first nonempty file wins.
const INSTRUCTIONS: [&str; 2] = ["AGENTS.md", "agents.md"];

/// Sources passed to the rules after registration.
pub(super) struct Sources {
    /// User and managed `config.toml` files.
    pub configs: Configs,
    pub policy: Policy,
    pub trust: Trust,
    pub mcp: mcp::Files,
    pub plugins: Plugins,
    /// The `SYSTEM.md` file that replaces the default system prompt.
    pub system_prompt: Option<usize>,
    pub terminal: Option<usize>,
    pub instructions: Vec<usize>,
    pub extensions: Extensions,
}

/// Registers a file in the current layer and returns its ID. Returns no ID if the file is missing
/// or already registered.
pub(super) fn register(scan: &mut Discovery<'_>, name: &str, kind: Category) -> Option<usize> {
    // When the home directory is the repository root, the same file serves both the user and the
    // project.
    if scan.catalog.paths.contains(&scan.root.join(name)) {
        return None;
    }
    scan.register_file_index(name, kind)
}

/// Whether the file contains no text. Unreadable files don't count as blank.
pub(super) fn blank(scan: &mut Discovery<'_>, file: usize) -> bool {
    let empty = |c: char| c.is_whitespace() || c == '\u{feff}';
    scan.opening(file)
        .is_some_and(|(text, more)| !more && text.trim_matches(empty).is_empty())
}

/// Registers each layer's files in order.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    record: Option<&crate::tools::ProjectRecord>,
) -> Sources {
    let home = scan.home.map_or_else(
        || scan.named_home("KIMI_CODE_HOME", ".kimi-code"),
        Path::to_path_buf,
    );
    scan.layer(Scope::Personal, home.clone());
    let config = register(scan, "config.toml", Category::Settings);
    let terminal = register(scan, "tui.toml", Category::TerminalSettings);
    let system_prompt = register(scan, "SYSTEM.md", Category::SystemPrompt);
    let mut mcp = mcp::Files {
        personal: register(scan, "mcp.json", Category::Mcp),
        ..mcp::Files::default()
    };

    let mut configs = Configs::default();
    if let Some(file) = config {
        configs.add(scan, file, false);
    }
    let managed = managed::collect(scan, &mut configs);
    mcp.managed = managed.mcp;
    let trust = trust::find(scan, &configs, &home);

    let project = scan
        .project
        .map(|project| Project::new(scan, project.to_path_buf()));
    let mut local = None;
    if let Some(project) = &project {
        scan.layer(project.scope(&project.root), project.root.clone());
        mcp.project
            .extend(register(scan, ".mcp.json", Category::Mcp));
        local = register(scan, ".kimi-code/local.toml", Category::Settings);
        scan.layer(Scope::Project, project.current.clone());
        mcp.project
            .extend(register(scan, ".kimi-code/mcp.json", Category::Mcp));
    }
    let mut instructions = instructions(scan, &home, project.as_ref());
    instructions.extend(managed.instructions);

    let mut extensions = Extensions::default();
    extensions.shared(scan, Scope::Personal, home.clone(), Tier::User);
    let shared = scan.roots.home.join(".agents");
    extensions.shared(scan, Scope::Compatibility, shared, Tier::User);
    if let Some(project) = &project {
        for name in [".kimi-code", ".agents"] {
            let scope = project.scope(&project.root);
            extensions.shared(scan, scope, project.root.join(name), Tier::Project);
        }
        if let Some(file) = local {
            super::local::apply(
                scan,
                file,
                &trust,
                &managed.policy,
                project,
                &mut extensions,
                record.is_some_and(|entry| entry.managed),
            );
        }
        // Process the legacy directory before the registered directory. Both share the set of skill
        // directories already checked.
        // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectDirs/projectDirsService.ts#L128-L134>
        if let Some(record) = record {
            configured::additional(
                scan,
                project,
                None,
                record
                    .additional_dirs
                    .iter()
                    .map(String::as_str)
                    .filter(|name| Path::new(name).is_absolute()),
                &mut extensions,
            );
        }
    }
    configured::collect(scan, &configs, project.as_ref(), &mut extensions);
    let plugins = plugins::collect(
        scan,
        &home,
        managed.plugins,
        &managed.policy,
        &mut extensions,
    );
    Sources {
        configs,
        policy: managed.policy,
        trust,
        mcp,
        plugins,
        system_prompt,
        terminal,
        instructions,
        extensions,
    }
}

/// The location of the current project.
pub(super) struct Project {
    pub current: PathBuf,
    /// The nearest Git repository root, or `current` if there's no repository.
    pub root: PathBuf,
}

impl Project {
    /// Finds the repository containing `current`.
    fn new(scan: &Discovery<'_>, current: PathBuf) -> Self {
        Self {
            root: repository(scan.roots, &current, false),
            current,
        }
    }

    /// Whether a directory counts as the current project or an ancestor.
    fn scope(&self, dir: &Path) -> Scope {
        if dir == self.current {
            Scope::Project
        } else {
            Scope::Parent
        }
    }
}

/// Registers all instructions and returns nonempty files in concatenation order. The user directory
/// comes first, then the shared directory, then each directory from the repository root to the
/// current directory.
fn instructions(scan: &mut Discovery<'_>, home: &Path, project: Option<&Project>) -> Vec<usize> {
    let mut found = Vec::new();
    scan.layer(Scope::Personal, home.to_path_buf());
    first(scan, &INSTRUCTIONS[..1], &mut found);
    scan.layer(Scope::Compatibility, scan.roots.home.join(".agents"));
    first(scan, &INSTRUCTIONS, &mut found);
    let Some(project) = project else {
        return found;
    };
    let mut dirs: Vec<_> = scan
        .roots
        .ancestors(&project.current)
        .take_while(|dir| dir.starts_with(&project.root))
        .collect();
    dirs.reverse();
    for dir in dirs {
        let scope = project.scope(&dir);
        scan.layer(scope, dir.join(".kimi-code"));
        first(scan, &INSTRUCTIONS[..1], &mut found);
        scan.layer(scope, dir);
        first(scan, &INSTRUCTIONS, &mut found);
    }
    found
}

/// Registers the first nonempty instruction file in the current layer. Also registers empty files
/// so the rules can explain why they were skipped.
fn first(scan: &mut Discovery<'_>, names: &[&str], found: &mut Vec<usize>) {
    let mut empty = None;
    for name in names {
        // On a case-insensitive volume, both names refer to the same file.
        let same = empty.is_some_and(|file: usize| {
            let reg = scan.catalog.registry[file].as_ref();
            let other = text::stamp(&scan.root.join(name));
            reg.zip(other)
                .is_some_and(|(reg, other)| reg.stamp.identity() == other.identity())
        });
        if same {
            continue;
        }
        let Some(file) = register(scan, name, Category::Instructions) else {
            continue;
        };
        found.push(file);
        // Skip broken links and empty files and try the next name.
        let skipped = match scan.catalog.files[file].problem {
            Some(problem) => problem == ReferenceProblem::BrokenLink,
            None => blank(scan, file),
        };
        if !skipped {
            return;
        }
        empty = Some(file);
    }
}

//! Registers OpenCode extension directories and derives OpenCode IDs from paths. The `definitions`
//! module handles overrides and merges. Skill scanning follows
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/skill-scan.ts>.
//! ID rules follow skill-file.ts, agent.ts, and command.ts in the same directory.
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, TreeRules, tree::Package};
use std::path::{Path, PathBuf};

/// Directories OpenCode ignores when scanning skills and subagents, plus secret directories
/// Layerglass skips.
const IGNORED: &[&str] = &[
    "node_modules",
    ".git",
    ".venv",
    "venv",
    "__pycache__",
    ".ssh",
    "credentials",
];

/// Command directories have no ignore list. Only secret directories are excluded.
const PRIVATE: &[&str] = &[".ssh", "credentials"];

/// Search depth below a skill source. The source directory itself is at depth zero.
const SKILL_DEPTH: usize = 6;

/// An extension file and its identity in OpenCode.
pub(super) struct Entry {
    pub file: usize,
    /// The first file ID in this source. Determines the order of sources.
    pub source: usize,
    /// The ID derived from the path. Unset when the entire source directory is unreadable because
    /// it could contain any name.
    pub id: Option<String>,
    /// Files in the legacy `mode` directory always define primary agents.
    pub primary: bool,
}

/// All named extensions registered in load order.
#[derive(Default)]
pub(super) struct Extensions {
    pub entries: Vec<Entry>,
    /// Registered skill source directories. Each directory loads only once.
    skill_roots: Vec<PathBuf>,
}

impl Extensions {
    /// All extensions in a configuration directory. Both singular and plural directory names work,
    /// with the singular form loading first.
    pub(super) fn directory(&mut self, scan: &mut Discovery<'_>) {
        for dir in ["skill", "skills"] {
            self.skills(scan, dir);
        }
        for dir in ["agent", "agents"] {
            let rules = TreeRules {
                skip: IGNORED,
                ..TreeRules::new(&[".md"])
            };
            self.tree(scan, dir, Category::Agents, rules, local_id);
        }
        for dir in ["mode", "modes"] {
            let rules = TreeRules {
                skip: IGNORED,
                max_depth: Some(0),
                ..TreeRules::new(&[".md"])
            };
            self.tree(scan, dir, Category::Agents, rules, local_id);
        }
        for dir in ["command", "commands"] {
            let rules = TreeRules {
                skip: PRIVATE,
                ..TreeRules::new(&[".md"])
            };
            self.tree(scan, dir, Category::Commands, rules, local_id);
        }
        plugins(scan);
        tools(scan);
    }

    /// One skill source. If a directory contains `SKILL.md`, only that file loads from it. Each
    /// other Markdown file directly under the source root defines a skill.
    pub(super) fn skills(&mut self, scan: &mut Discovery<'_>, dir: &str) {
        let root = scan.root.join(dir);
        if self.skill_roots.contains(&root) {
            return;
        }
        self.skill_roots.push(root);
        let rules = TreeRules {
            hidden: false,
            skip: IGNORED,
            max_depth: Some(SKILL_DEPTH),
            accepts: |path, depth| depth == 0 || path.ends_with("SKILL.md"),
            package: Some(Package {
                marker: "SKILL.md",
                descend: |_, _| false,
            }),
            ..TreeRules::new(&[".md"])
        };
        self.tree(scan, dir, Category::Skills, rules, skill_id);
    }

    /// Walks a directory and records newly registered files and their IDs.
    fn tree(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        kind: Category,
        rules: TreeRules<'_>,
        id: fn(&Path, &Path) -> Option<String>,
    ) {
        let root = scan.root.join(dir);
        let source = scan.catalog.files.len();
        scan.tree(dir, kind, rules);
        for file in source..scan.catalog.files.len() {
            self.entries.push(Entry {
                file,
                source,
                id: id(&root, &scan.catalog.paths[file]),
                primary: matches!(dir, "mode" | "modes"),
            });
        }
    }
}

/// Uses the parent directory name for `SKILL.md` and strips `.md` from standalone filenames. The
/// front matter `name` affects display only.
fn skill_id(root: &Path, path: &Path) -> Option<String> {
    if path == root {
        return None;
    }
    if path.ends_with("SKILL.md") {
        return Some(path.parent()?.file_name()?.to_str()?.to_owned());
    }
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(".md").unwrap_or(name).to_owned())
}

/// Derives command and subagent IDs from the relative path without the enclosing directory name or
/// `.md` suffix. Joins subdirectories with `/`.
fn local_id(root: &Path, path: &Path) -> Option<String> {
    let local = path.strip_prefix(root).ok()?.to_str()?;
    if local.is_empty() {
        return None;
    }
    let id = local.replace(std::path::MAIN_SEPARATOR, "/");
    Some(id.strip_suffix(".md").unwrap_or(&id).to_owned())
}

/// Plugins are scripts or directories directly under the plugin root. For directories, checks
/// `package.json` first, then the `server` and `index` entry points. Lists only names because
/// execution depends on the entry point code.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/source-directory.ts>
fn plugins(scan: &mut Discovery<'_>) {
    for dir in ["plugin", "plugins"] {
        let first = scan.catalog.files.len();
        let rules = TreeRules {
            max_depth: Some(1),
            accepts: |path, depth| match path.file_name().and_then(|name| name.to_str()) {
                Some("package.json") => depth == 1,
                Some("server.ts" | "server.js") if depth == 1 => true,
                // If both `server` and `index` exist, OpenCode uses `server` first.
                Some("index.ts" | "index.js") if depth == 1 => ["server.ts", "server.js"]
                    .iter()
                    .all(|name| paths::real_file(&path.with_file_name(name)).is_none()),
                _ => depth == 0,
            },
            package: Some(Package {
                marker: "package.json",
                descend: |_, _| false,
            }),
            ..TreeRules::new(&[".ts", ".js", "package.json"])
        };
        let root = scan.root.join(dir);
        scan.tree(dir, Category::Plugins, rules);
        for file in first..scan.catalog.files.len() {
            let path = &scan.catalog.paths[file];
            let name = path
                .strip_prefix(&root)
                .ok()
                .and_then(|local| local.components().next())
                .map(|name| name.as_os_str().to_string_lossy().into_owned());
            if let Some(name) = name
                && scan.catalog.files[file].problem.is_none()
            {
                if path.ends_with("package.json") {
                    scan.catalog.files[file].plugin_root = path.parent().map(Path::to_owned);
                }
                scan.record(
                    file,
                    Fact::new(
                        Category::Plugins,
                        &name,
                        State::Declared,
                        Reason::LoadingNotChecked,
                        None,
                    ),
                );
            }
        }
    }
}

/// Custom tool scripts. Version 2.x gets tools from plugins and no longer reads this directory.
/// <https://opencode.ai/docs/migrate-v1/>
fn tools(scan: &mut Discovery<'_>) {
    for dir in ["tool", "tools"] {
        let first = scan.catalog.files.len();
        scan.tree(dir, Category::Tools, TreeRules::new(&[".ts", ".js"]));
        for file in first..scan.catalog.files.len() {
            if super::legacy(scan.version) || scan.catalog.files[file].problem.is_some() {
                continue;
            }
            let name = scan.catalog.entry_name(file);
            scan.record(
                file,
                Fact::new(
                    Category::Tools,
                    &name,
                    State::Disabled,
                    Reason::NotRead,
                    None,
                ),
            );
        }
    }
}

/// Resolves local plugins to absolute paths relative to the settings file. Strips versions from
/// ordinary npm packages and leaves aliases, URLs, and Git sources for npm to resolve.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/source.ts#L140-L154>
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/util/src/npm.ts#L71-L89>
pub(super) fn plugin_target(config: &Path, spec: &str) -> Option<String> {
    static PACKAGE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^((?:@[\w.-]+/)?[a-zA-Z0-9~-][\w.~-]*)(?:@[^@:/\\#]*)?$").unwrap()
    });
    let path = if let Some(uri) = spec.strip_prefix("file://") {
        file_url(uri)?
    } else if spec.starts_with("./") || spec.starts_with("../") || Path::new(spec).is_absolute() {
        config.parent()?.join(spec)
    } else {
        return Some(PACKAGE.captures(spec)?[1].to_owned());
    };
    paths::normalize(&path).to_str().map(str::to_owned)
}

/// Decodes only the path of a local file URL without accessing it.
fn file_url(uri: &str) -> Option<PathBuf> {
    let path = uri
        .strip_prefix("localhost")
        .unwrap_or(uri)
        .split(['?', '#'])
        .next()?;
    let mut input = path.strip_prefix('/')?.bytes();
    let mut decoded = vec![b'/'];
    while let Some(byte) = input.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let hex = [input.next()?, input.next()?];
        let value = u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?;
        if value == b'/' || cfg!(windows) && value == b'\\' {
            return None;
        }
        decoded.push(value);
    }
    let path = String::from_utf8(decoded).ok()?;
    let path = if cfg!(windows) { &path[1..] } else { &path };
    Path::new(path).is_absolute().then(|| PathBuf::from(path))
}

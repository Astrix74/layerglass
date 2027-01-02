//! Each subagent is a Markdown file in `agents/` or one of its subdirectories. Files Claude Code
//! skips still appear with the reason.
//!
//! In `tools/claude/mod.rs`, `setup` calls `kind` after reading Skills so subagents can link to
//! preloaded skills. The project page calls `in_project` from `project/kinds.rs`. `uses.rs` finds
//! the skills a subagent preloads and its memory files.
//!
//! Official documentation: <https://code.claude.com/docs/en/sub-agents> ("Choose the subagent
//! scope", "Frontmatter reference", "Subagent files Claude Code skips", and "Enable persistent
//! memory"), <https://code.claude.com/docs/en/plugins/components> ("Agents", "Frontmatter fields in
//! plugin agents", and "Organize agents in subfolders"), and
//! <https://code.claude.com/docs/en/claude-directory>.

/// The skills a subagent preloads and its memory files.
mod uses;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::plugins::{Part, Plugin, Registry};
use super::settings::Effective;
use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{AgentSkip, Detail, Group, Item, Kind, KindId, Source, Subagent};
use crate::reading::Builder;
use crate::reading::folder_tree;
use crate::reading::frontmatter;
use crate::sources::repo;
use uses::{memory, preloads};

/// The row's name and description already show these values, so they don't appear again as separate
/// fields.
const NOT_FIELDS: [&str; 2] = ["name", "description"];

/// Plugin subagents ignore these fields (see "Frontmatter fields in plugin agents" in
/// plugins/components).
const IGNORED_IN_PLUGIN: [&str; 4] = ["permissionMode", "hooks", "mcpServers", "initialPrompt"];

/// The maximum number of characters in `name`. Longer names are rejected (see "Frontmatter
/// reference" in sub-agents).
const MAX_NAME: usize = 256;

/// The directory name for subagent memory. With `memory: user`, memory lives in this setup's
/// directory. With `memory: project`, it lives in the project's `.claude` directory (see "Enable
/// persistent memory" in the official sub-agents documentation).
const MEMORY_FOLDER: &str = "agent-memory";

/// The directory name for `memory: local`. This directory also lives under the project's `.claude`
/// directory but stays out of version control (same source as above).
const LOCAL_MEMORY_FOLDER: &str = "agent-memory-local";

/// Lists managed subagents, user subagents (`.md` files anywhere under `agents/` in the setup
/// directory `home`), and subagents from enabled plugins in `registry` on the tool page. Looks up
/// preloaded skills by name in `skills`, which has already been read.
pub(crate) fn kind(
    roots: &Roots,
    home: &Path,
    registry: &Registry,
    skills: &Kind,
    effective: &Effective,
    b: &mut Builder,
) -> Kind {
    let mut items = Vec::new();
    let managed = super::managed_path(roots, ".claude/agents");
    let places = [
        (managed, Source::Managed),
        (home.join("agents"), Source::User),
    ];
    for (dir, source) in places {
        b.idle(
            crate::tools::claude::settings::rules::customization::blocked(
                effective,
                source,
                KindId::Subagents,
                false,
            ),
        );
        for path in b.files_below(&dir, "md") {
            items.push(own_agent(&path, source, home, None, skills, roots, b));
        }
        b.idle(false);
    }
    for (plugin, root) in registry.on() {
        for (path, folders) in plugin_agents(plugin, root, b) {
            items.push(plugin_agent(&path, &folders, plugin, skills, b));
        }
    }
    // Register all files under agent-memory/ as described in claude-directory, including memory no
    // subagent uses anymore.
    b.idle(
        crate::tools::claude::settings::rules::customization::blocked(
            effective,
            Source::User,
            KindId::Subagents,
            false,
        ),
    );
    let _ = folder_tree::read(roots, &home.join(MEMORY_FOLDER), &HashMap::new(), b);
    b.idle(false);
    crate::tools::claude::settings::rules::customization::mark(&mut items, effective);
    Kind {
        id: KindId::Subagents,
        files: Vec::new(),
        items: settle(items),
        unread: Vec::new(),
    }
}

/// Selects directories by source, then flags valid definitions in the same directory tree when
/// precedence can't resolve a conflict. A project definition with the same name can still override
/// the entire group of user definitions on the tool page. See
/// <https://code.claude.com/docs/en/sub-agents#choose-the-subagent-scope>.
pub(super) fn settle(mut items: Vec<Item>) -> Vec<Item> {
    for item in &mut items {
        if let Detail::Subagent(agent) = &mut item.detail
            && agent.skip == Some(AgentSkip::SharedName)
        {
            agent.skip = None;
        }
    }
    let mut items = crate::rules::settle_subagents(items);
    let mut counts = HashMap::new();
    for item in &items {
        if item.source != Source::Plugin && !skipped(item) {
            *counts.entry(item.name.clone()).or_insert(0usize) += 1;
        }
    }
    for item in &mut items {
        if item.source != Source::Plugin
            && counts.get(&item.name).is_some_and(|n| *n > 1)
            && let Detail::Subagent(agent) = &mut item.detail
            && agent.skip.is_none()
        {
            agent.skip = Some(AgentSkip::SharedName);
        }
    }
    items
}

/// Reads the project's own subagents and those supplied by plugins enabled only in this project
/// (`here`) for the project page. `home` is this setup's directory, `dir` is the project directory,
/// and `skills` holds the skills available to preload from both the setup and the project.
/// Registers `agent-memory/` and `agent-memory-local/` under the project's `.claude` directory in
/// "Source files".
pub(crate) fn in_project(
    roots: &Roots,
    home: &Path,
    dir: &Path,
    skills: &Kind,
    here: &Registry,
    effective: &Effective,
    b: &mut Builder,
) -> Kind {
    let mut items: Vec<Item> = Vec::new();
    // Check each level from the project directory up to the repository root. The nearest definition
    // of each name wins (see "Choose the subagent scope" in sub-agents). A subagent Claude Code
    // skips doesn't hide a more distant one with the same name. List the skipped subagent with the
    // reason.
    for folder in repo::folders_up(roots, dir) {
        b.idle(
            crate::tools::claude::settings::rules::customization::blocked(
                effective,
                Source::Project,
                KindId::Subagents,
                false,
            ),
        );
        let nearer = items.len();
        for path in b.files_below(&folder.join(".claude").join("agents"), "md") {
            // All projects share `memory: user` in the setup directory. Memory for `project` and
            // `local` lives in this project.
            let agent = own_agent(&path, Source::Project, home, Some(dir), skills, roots, b);
            if !items[..nearer]
                .iter()
                .any(|i| i.name == agent.name && !skipped(i))
            {
                items.push(agent);
            }
        }
        b.idle(false);
    }
    for (plugin, root) in here.on() {
        for (path, folders) in plugin_agents(plugin, root, b) {
            items.push(plugin_agent(&path, &folders, plugin, skills, b));
        }
    }
    // All files in these two project memory directories belong to subagents. Register them so they
    // appear in "Source files".
    for name in [MEMORY_FOLDER, LOCAL_MEMORY_FOLDER] {
        b.idle(
            crate::tools::claude::settings::rules::customization::blocked(
                effective,
                Source::Project,
                KindId::Subagents,
                false,
            ),
        );
        let _ = folder_tree::read(roots, &dir.join(".claude").join(name), &HashMap::new(), b);
        b.idle(false);
    }
    crate::tools::claude::settings::rules::customization::mark(&mut items, effective);
    Kind {
        id: KindId::Subagents,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Returns the plugin's subagent files under `agents/` in `root`, including subdirectories, or the
/// files listed in the manifest instead. Manifest entries must be files and load without
/// subdirectory names (see "Organize agents in subfolders" in plugins/components). Each file comes
/// with the subdirectory components that count toward its name.
fn plugin_agents(plugin: &Plugin, root: &Path, b: &mut Builder) -> Vec<(PathBuf, Vec<String>)> {
    if !plugin.declared().any(|d| d.sets("agents")) {
        let dir = root.join("agents");
        return b
            .files_below(&dir, "md")
            .into_iter()
            .map(|path| {
                // Each directory component between `agents/` and the file.
                let folders = path
                    .parent()
                    .and_then(|p| p.strip_prefix(&dir).ok())
                    .map(|rest| {
                        rest.components()
                            .map(|c| c.as_os_str().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                (path, folders)
            })
            .collect();
    }
    plugin
        .declared()
        .flat_map(|d| d.parts("agents", root))
        .filter_map(|part| match part {
            Part::Path(path) if paths::real_file(&path).is_some() => Some((path, Vec::new())),
            _ => None,
        })
        .collect()
}

/// Returns the file name without its extension.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Checks whether Claude Code skips the subagent in this row. Treats other kinds of items as never
/// skipped.
fn skipped(item: &Item) -> bool {
    matches!(&item.detail, Detail::Subagent(agent) if agent.skip.is_some())
}

/// Returns the reason Claude Code skips this subagent file. The file may lack `name`, have a `name`
/// that starts with `-`, contains `:`, or is too long, or have a `name` but no `description` (see
/// "Subagent files Claude Code skips" in sub-agents). Returns `None` if Claude Code doesn't skip
/// the file.
fn skip_reason(name: Option<&str>, description: Option<&str>) -> Option<AgentSkip> {
    let name = match name {
        None => return Some(AgentSkip::NoName),
        Some(name) => name,
    };
    if name.starts_with('-') || name.contains(':') || name.chars().count() > MAX_NAME {
        return Some(AgentSkip::BadName);
    }
    description.is_none().then_some(AgentSkip::NoDescription)
}

/// Builds a row for a managed, user, or project subagent file at `path`. `source` identifies its
/// source. Memory lookup uses both the setup directory `home` and the project directory `project`,
/// which is `None` on the tool page. `skills` holds the skills available to preload. Lists files
/// Claude Code skips with the reason but doesn't look up their memory.
fn own_agent(
    path: &Path,
    source: Source,
    home: &Path,
    project: Option<&Path>,
    skills: &Kind,
    roots: &Roots,
    b: &mut Builder,
) -> Item {
    let file = b.file(path);
    let head = frontmatter::read(b, &file);
    let name = head.text("name");
    let description = head.text("description");
    let header = super::header::diagnostic(b, &file, source);
    let skip = if header.is_some() {
        Some(AgentSkip::HeaderTooLarge)
    } else {
        skip_reason(name.as_deref(), description.as_deref())
    };
    let diagnostic = match skip {
        Some(AgentSkip::HeaderTooLarge) => header,
        Some(AgentSkip::NoDescription) => crate::model::DefinitionDiagnostic::required(
            file.clone(),
            vec!["description".to_owned()],
            None,
        ),
        Some(AgentSkip::BadName) => Some(crate::model::DefinitionDiagnostic::new(
            file.clone(),
            crate::model::DiagnosticReason::AgentName,
            head.fields(&[])
                .into_iter()
                .find(|field| field.name == "name")
                .and_then(|field| field.value.written),
        )),
        _ => None,
    };
    // Display the file name if `name` is absent.
    let shown = name.unwrap_or_else(|| stem(path));
    let mut uses = preloads(&head, skills);
    if skip.is_none() {
        uses.extend(memory(&head, &shown, home, project, roots, b));
    }
    Item {
        id: ids::id('i', &["subagent", &Builder::key(path)]),
        group: Group::Plain,
        source,
        plugin: None,
        file,
        lines: None,
        detail: Detail::Subagent(Subagent {
            diagnostic,
            description,
            scoped_name: None,
            fields: head.fields(&NOT_FIELDS),
            uses,
            skip,
        }),
        name: shown,
    }
}

/// Builds a row for a plugin subagent file at `path`. Uses the file name if `name` is absent.
/// Subdirectories (`folders`) form part of the name used to invoke the subagent (see "Organize
/// agents in subfolders" in plugins/components). Lists any fields the plugin ignores separately.
fn plugin_agent(
    path: &Path,
    folders: &[String],
    plugin: &Plugin,
    skills: &Kind,
    b: &mut Builder,
) -> Item {
    let file = b.file(path);
    let head = frontmatter::read(b, &file);
    let diagnostic = super::header::diagnostic(b, &file, Source::Plugin);
    let skip = diagnostic.as_ref().map(|_| AgentSkip::HeaderTooLarge);
    let name = head.text("name").unwrap_or_else(|| stem(path));
    // The qualified name follows the form `<plugin>:<folder>:…:<name>`.
    let mut scoped = vec![plugin.namespace.clone()];
    scoped.extend_from_slice(folders);
    scoped.push(name.clone());
    let mut fields = head.fields(&NOT_FIELDS);
    for field in &mut fields {
        if IGNORED_IN_PLUGIN.contains(&field.name.as_str()) {
            field.ignored = Some(crate::model::FieldOff::PluginSubagent);
        }
    }
    Item {
        id: ids::id('i', &["subagent", &Builder::key(path)]),
        group: Group::Plain,
        source: Source::Plugin,
        plugin: Some(plugin.item.clone()),
        name,
        file,
        lines: None,
        detail: Detail::Subagent(Subagent {
            diagnostic,
            description: head.text("description"),
            scoped_name: Some(scoped.join(":")),
            fields,
            uses: preloads(&head, skills),
            skip,
        }),
    }
}

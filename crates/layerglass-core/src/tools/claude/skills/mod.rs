//! The Skills tab covers skills and legacy commands. The tool page lists managed and user skills,
//! skills synced from claude.ai, and skills from enabled plugins. When names conflict, it marks the
//! items that won't run.
//!
//! In `tools/claude/mod.rs`, `setup` calls `kind`. The project reader in `project/kinds.rs` calls
//! `in_project`. This module defines the `Reader` for skill directories and command files.
//! `in_plugin.rs` handles plugins, `account.rs` handles `skillOverrides` and sync directories, and
//! `precedence.rs` resolves name conflicts. Subagents look up skills to preload by name in this
//! kind.
//!
//! Official documentation: <https://code.claude.com/docs/en/skills> ("Choose where skills load",
//! "How a skill gets its command name", "Frontmatter reference", "Skills synced from claude.ai",
//! and "Override skill visibility from settings"),
//! <https://code.claude.com/docs/en/plugins/components> ("Skills" and "Commands"), and
//! <https://code.claude.com/docs/en/plugins/manifest-reference> ("How each key combines with its
//! default location").

/// How this setup's account and settings determine which claude.ai sync directory applies and what
/// `skillOverrides` specifies.
mod account;
/// Skills and commands supplied by plugins.
mod in_plugin;
/// Skills the project adds and changes it makes to this setup's skills.
mod in_project;
/// Determines which skill runs when several share a name.
mod precedence;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) use in_project::in_project;

use super::plugins::{Plugin, Registry};
use super::settings::{Effective, Files};
use crate::format::markdown;
use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{Detail, Group, Item, Kind, KindId, Skill, Source};
use crate::reading::Builder;
use crate::reading::folder_tree;
use crate::reading::frontmatter;

/// The row's name and command already include this information, so it doesn't appear again as
/// separate fields.
const NOT_FIELDS: [&str; 3] = ["name", "description", "argument-hint"];

/// The main file in each skill directory.
const SKILL_FILE: &str = "SKILL.md";

/// Builds the Skills tab on the tool page. Reads managed skills, user skills under `skills/` in the
/// setup directory `home` (excluding directories that are themselves plugins), user commands in
/// `commands/`, skills the current account synced from claude.ai, and items from enabled plugins in
/// `registry`, in that order. Finally, resolves name conflicts. `files` holds the settings files
/// for this setup.
pub(crate) fn kind(
    roots: &Roots,
    home: &Path,
    files: &Files,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let overrides = account::overrides(effective, b);
    let mut r = Reader {
        roots,
        b,
        overrides,
        blocked_sources: crate::tools::claude::settings::rules::customization::blocked_sources(
            effective,
            KindId::Skills,
        ),
        seen: HashSet::new(),
        items: Vec::new(),
    };
    let managed = super::managed_path(roots, ".claude/skills");
    r.skills_in(&managed, &Origin::own(Source::Managed), &[]);
    r.skills_in(
        &home.join("skills"),
        &Origin::own(Source::User),
        &registry.skill_folders,
    );
    r.commands_in(&home.join("commands"), &Origin::own(Source::User));
    // The directory synced by the current account.
    let synced = account::synced_folder(home, files, r.b);
    if let Some(folder) = &synced {
        r.skills_in(folder, &Origin::own(Source::Synced), &[]);
    }
    // Skills synced by other accounts stay on disk without loading. They appear only in "Source
    // files", marked as having no effect. If the account can't be read, ownership is unknown, so
    // omit that mark.
    r.b.idle(account::account_is_known(files, r.b));
    for other in r.b.folders_in(&home.join("skills/synced")) {
        if Some(&other) != synced.as_ref() {
            let _ = folder_tree::read(roots, &other, &HashMap::new(), r.b);
        }
    }
    r.b.idle(false);
    for (plugin, root) in registry.on() {
        r.plugin_skills(plugin, root);
        r.plugin_commands(plugin, root);
    }
    let mut items = r.items;
    crate::tools::claude::settings::rules::customization::mark(&mut items, effective);
    precedence::settle(&mut items);
    Kind {
        id: KindId::Skills,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Where a skill comes from.
struct Origin<'a> {
    source: Source,
    /// The plugin that supplies the skill, or `None` for a skill outside a plugin.
    plugin: Option<&'a Plugin>,
}

impl Origin<'_> {
    /// A skill from `source` that doesn't come from a plugin.
    fn own(source: Source) -> Self {
        Self {
            source,
            plugin: None,
        }
    }

    /// A skill supplied by `plugin`.
    fn in_plugin(plugin: &Plugin) -> Origin<'_> {
        Origin {
            source: Source::Plugin,
            plugin: Some(plugin),
        }
    }

    /// Returns the command to type. Prefixes a plugin skill with the plugin name unless `name`
    /// already includes it (see "How a skill gets its command name" in skills). Appends `hint`, the
    /// value of `argument-hint`.
    fn command(&self, name: &str, hint: Option<&str>) -> String {
        let full = match self.plugin {
            Some(p) if !name.starts_with(&format!("{}:", p.namespace)) => {
                format!("/{}:{name}", p.namespace)
            }
            _ => format!("/{name}"),
        };
        match hint {
            Some(hint) => format!("{full} {hint}"),
            None => full,
        }
    }

    /// Names that can be used only in plugins. `synced` is the directory for skills from claude.ai,
    /// and `anthropic-skills` is their runtime namespace (see "Choose where skills load" in
    /// skills).
    fn reserves(&self, name: &str) -> bool {
        self.plugin.is_none()
            && (name.eq_ignore_ascii_case("synced")
                || name == "anthropic-skills"
                || name.starts_with("anthropic-skills:"))
    }
}

/// Reads skills and commands and collects the results in `items`.
struct Reader<'a, 'b> {
    roots: &'a Roots,
    b: &'a mut Builder<'b>,
    /// What `skillOverrides` specifies for each name.
    overrides: account::Overrides,
    /// Sources the administrator has disabled. Files read from them remain visible but have no
    /// effect.
    blocked_sources: Vec<Source>,
    /// Resolved files already listed. Several locations can point to the same skill, which loads
    /// only once.
    seen: HashSet<PathBuf>,
    items: Vec<Item>,
}

impl Reader<'_, '_> {
    /// Reads each `<folder>/SKILL.md` under the skills directory `dir`. Excludes directories in
    /// `skip` because they are plugins themselves. Also skips reserved names (see
    /// `Origin::reserves`).
    fn skills_in(&mut self, dir: &Path, origin: &Origin, skip: &[PathBuf]) {
        for folder in self.b.folders_in(dir) {
            let name = folder_name(&folder);
            if !skip.contains(&folder) && !origin.reserves(&name) {
                self.skill_folder(&folder, &name, origin);
            }
        }
    }

    /// Reads `SKILL.md` in the skill directory `folder`. Uses `fallback` as the name when the front
    /// matter omits `name`.
    fn skill_folder(&mut self, folder: &Path, fallback: &str, origin: &Origin) {
        let file = folder.join(SKILL_FILE);
        self.add(&file, Some(folder), fallback, Group::Plain, origin);
    }

    /// Reads every `.md` file in the commands directory `dir`, including subdirectories.
    /// Subdirectory names become part of the command name, so `a/b.md` becomes `a:b`.
    fn commands_in(&mut self, dir: &Path, origin: &Origin) {
        for file in self.b.files_below(dir, "md") {
            let name = command_name(dir, &file);
            if !origin.reserves(&name) {
                self.add(&file, None, &name, Group::Commands, origin);
            }
        }
    }

    /// Adds a skill or command from `file`. `folder` is the skill directory, absent for commands.
    /// `fallback` supplies the name when `name` is missing, `group` distinguishes skills from
    /// commands, and `origin` identifies the source. Skips missing files and resolved files already
    /// listed.
    fn add(
        &mut self,
        file: &Path,
        folder: Option<&Path>,
        fallback: &str,
        group: Group,
        origin: &Origin,
    ) {
        let Some(real) = paths::real_file(file) else {
            return;
        };
        // If `insert` returns false, this resolved file is already listed.
        if !self.seen.insert(real.clone()) {
            return;
        }
        self.b.idle(self.blocked_sources.contains(&origin.source));
        let (id, folder) = if folder.is_some() {
            let Some(item) = folder_tree::skill(self.roots, file, &real, self.b) else {
                return;
            };
            item
        } else {
            (self.b.file(file), None)
        };
        let head = frontmatter::read(self.b, &id);
        // A command takes its name from the file because it has no `name` field (see skills).
        let name = match group {
            Group::Commands => None,
            _ => head.text("name"),
        }
        .unwrap_or_else(|| fallback.to_owned());
        let hint = head.written("argument-hint");
        // Plugin skills are unaffected by `skillOverrides` (see skills).
        let (visibility, uses) = match origin.plugin {
            None => self
                .overrides
                .get(&name)
                .map(|(value, uses)| (Some(value.clone()), uses.clone()))
                .unwrap_or_default(),
            Some(_) => (None, Vec::new()),
        };
        // The front matter determines who can use the item. Borrow the fields to check before
        // moving them into the item.
        let fields = head.fields(&NOT_FIELDS);
        let (manual_only, claude_only) = markdown::invocation(&fields);
        self.items.push(Item {
            id: ids::id('i', &["skill", &Builder::key(file)]),
            group,
            source: origin.source,
            plugin: origin.plugin.map(|p| p.item.clone()),
            detail: Detail::Skill(Skill {
                diagnostic: super::header::diagnostic(self.b, &id, origin.source),
                blocked_by_policy: false,
                // Use the first line of the body if `description` is missing.
                description: head.text("description").or(head.first_line.clone()),
                command: origin.command(&name, hint.as_deref()),
                fields,
                manual_only,
                claude_only,
                folder,
                visibility,
                uses,
                replaced_by: None,
            }),
            name,
            file: id,
            lines: None,
        });
        self.b.idle(false);
    }
}

/// Returns the last component of the path.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Derives the command name for `file` in the commands directory `dir`. Drops the extension and
/// joins path components with colons, so `a/b.md` becomes `a:b`.
fn command_name(dir: &Path, file: &Path) -> String {
    let rest = file.strip_prefix(dir).unwrap_or(file).with_extension("");
    rest.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(":")
}

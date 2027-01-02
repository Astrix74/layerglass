//! Codex loads skills from `~/.agents/skills`, `/etc/codex/skills`, its own bundle and plugins (see
//! "Where Codex loads local skills" in <https://learn.chatgpt.com/docs/build-skills>). It also uses
//! two legacy locations. Codex 0.166 still loaded `~/.codex/skills` on 2026-11-01, although the
//! documentation no longer lists it. The `~/.codex/prompts` directory holds deprecated custom
//! prompts (see <https://learn.chatgpt.com/docs/custom-prompts>). Skills with the same name appear
//! separately.
//!
//! `tools/codex/mod.rs` calls `kind` to build the Skills tab on the tool page.
//! `tools/codex/project.rs` calls `in_project`. See `switches.rs` for how switches disable skills.

mod discovery;
/// Switches that disable skills in `[[skills.config]]` and `[skills.bundled]`.
mod switches;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::config::Effective;
use super::plugins::{Plugin, Registry, inside};
use crate::format::json::Node;
use crate::fs::paths::{self, Roots};
use crate::model::DefinitionDiagnostic;
use crate::model::ids;
use crate::model::{Detail, Group, Item, Kind, KindId, Skill, Source};
use crate::reading::Builder;
use crate::reading::folder_tree;
use crate::reading::frontmatter;
use switches::{SkillRule, skill_rules};

/// The file every skill directory must contain.
const SKILL_FILE: &str = "SKILL.md";

/// Assumes Codex stores bundled skills here. The documentation says only that they ship with Codex
/// and are enabled by default. This directory was observed on disk on 2026-11-04.
const BUNDLED_FOLDER: &str = "skills/.system";

/// Fields omitted from the remaining field list because the row and the first few lines of the
/// detail view already show them.
const NOT_FIELDS: [&str; 3] = ["name", "description", "argument-hint"];

/// Collects skill files across layers and records their sources, enabled states and name
/// collisions.
struct Reader<'a, 'b> {
    roots: &'a Roots,
    /// The `Builder` that registers files.
    b: &'a mut Builder<'b>,
    /// Name and path switches from `[[skills.config]]` with their source rows, including switches
    /// that explicitly enable skills.
    switches: Vec<SkillRule>,
    /// Whether `[skills.bundled] enabled = false` (see
    /// <https://learn.chatgpt.com/docs/build-skills>).
    bundled_off: bool,
    /// Resolved paths of `SKILL.md` files already read. Two links to the same directory lead to a
    /// single read.
    seen: HashSet<PathBuf>,
    items: Vec<Item>,
}

/// Builds the Skills tab on the tool page. Reads `~/.agents/skills`, legacy skills in
/// `<home>/skills`, bundled skills, `/etc/codex/skills`, enabled plugins' skills, then custom
/// prompts in `<home>/prompts`. `home` is the setup directory. `effective` supplies the skill
/// switches.
pub(super) fn kind(
    roots: &Roots,
    home: &Path,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let switches = skill_rules(roots, effective, b);
    let bundled_off = switches::bundled_off(effective);
    let mut r = Reader {
        roots,
        b,
        switches,
        bundled_off,
        seen: HashSet::new(),
        items: Vec::new(),
    };
    r.in_folder(
        &roots.home.join(".agents/skills"),
        Source::User,
        Group::Plain,
        None,
    );
    r.in_folder(
        &home.join("skills"),
        Source::User,
        Group::CodexOldSkills,
        None,
    );
    r.in_folder(
        &home.join(BUNDLED_FOLDER),
        Source::User,
        Group::CodexBundledSkills,
        None,
    );
    r.in_folder(
        &roots.system_path(super::SYSTEM_FOLDER).join("skills"),
        Source::Managed,
        Group::Plain,
        None,
    );
    for (plugin, root) in registry.on() {
        let dir = skills_folder(plugin, root);
        r.in_folder(&dir, Source::Plugin, Group::Plain, Some(plugin));
    }
    r.prompts(&home.join("prompts"));
    Kind {
        id: KindId::CodexSkills,
        files: Vec::new(),
        items: r.items,
        unread: Vec::new(),
    }
}

/// Project skills come from the chain of instruction directories and every project configuration
/// layer, including untrusted layers.
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/ext/skills/src/loader/discovery.rs>
pub(super) fn in_project<'a>(
    folders: &[PathBuf],
    layers: impl Iterator<Item = &'a Path>,
    effective: &Effective,
    b: &mut Builder,
) -> Kind {
    let roots = b.roots();
    let switches = skill_rules(roots, effective, b);
    let mut r = Reader {
        roots,
        b,
        switches,
        bundled_off: false,
        seen: HashSet::new(),
        items: Vec::new(),
    };
    for folder in layers {
        r.in_folder(
            &folder.join(".codex/skills"),
            Source::Project,
            Group::Plain,
            None,
        );
    }
    for folder in folders.iter().rev() {
        r.in_folder(
            &folder.join(".agents/skills"),
            Source::Project,
            Group::Plain,
            None,
        );
    }
    Kind {
        id: KindId::CodexSkills,
        files: Vec::new(),
        items: r.items,
        unread: Vec::new(),
    }
}

/// Portable plugins always use `skills/`. Other plugins can override it with a `skills` path
/// starting with `./` and staying inside the plugin.
fn skills_folder(plugin: &Plugin, root: &Path) -> PathBuf {
    if plugin
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.portable)
    {
        return root.join("skills");
    }
    plugin
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.settings())
        .and_then(|r| {
            r.node
                .get("skills")
                .and_then(Node::as_str)
                .and_then(|written| inside(root, written))
        })
        .unwrap_or_else(|| root.join("skills"))
}

impl Reader<'_, '_> {
    /// Checks only immediate subdirectories for the Agent Plugins format. Recurses through ordinary
    /// roots up to Codex's traversal limits and leaves deduplication to `skill`.
    fn in_folder(&mut self, dir: &Path, source: Source, group: Group, plugin: Option<&Plugin>) {
        let portable = plugin
            .and_then(|plugin| plugin.manifest.as_ref())
            .is_some_and(|manifest| manifest.portable);
        for folder in discovery::folders(dir, portable, self.b) {
            self.skill(&folder, source, group, plugin);
        }
    }

    /// Creates one item per skill directory containing `SKILL.md`. Uses `name` from the front
    /// matter or falls back to the directory name. Marks the skill `off` if `[[skills.config]]`
    /// disables it by name or path, or if it's bundled and `[skills.bundled]` disables the entire
    /// group.
    fn skill(&mut self, dir: &Path, source: Source, group: Group, plugin: Option<&Plugin>) {
        let file = dir.join(SKILL_FILE);
        let Some(real) = paths::real_file(&file) else {
            return;
        };
        // Another path already led to this `SKILL.md`.
        if !self.seen.insert(real.clone()) {
            return;
        }
        let Some((id, tree)) = folder_tree::skill(self.roots, &file, &real, self.b) else {
            return;
        };
        // Read front matter after masking secrets.
        let head = frontmatter::read(self.b, &id);
        let name = head
            .text("name")
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                dir.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            });
        // In Codex 0.177.3, skills/src/parser.rs limits names by character count and requires a
        // description.
        const MAX_NAME: usize = 64;
        let mut invalid = Vec::new();
        if name.chars().count() > MAX_NAME {
            invalid.push("name".to_owned());
        }
        let description = head.text("description").filter(|s| !s.trim().is_empty());
        if description.is_none() {
            invalid.push("description".to_owned());
        }
        let diagnostic = DefinitionDiagnostic::required(id.clone(), invalid, None);
        // The plugin's identity manifest determines the namespace. The cache, marketplace
        // registration and compatibility manifest may all give different names. See
        // ext/skills/src/loader/namespace.rs in Codex 0.172.
        let namespace = plugin
            .and_then(|p| p.manifest.as_ref()?.identity.json())
            .and_then(|read| read.node.get("name")?.as_str())
            .filter(|namespace| !namespace.is_empty());
        let name = if let Some(namespace) = namespace {
            format!("{namespace}:{name}")
        } else {
            name
        };
        // Use the last matching name or path rule, even if it re-enables the skill.
        let off = self
            .switches
            .iter()
            .rfind(|rule| rule.matches(&name, &real))
            .filter(|rule| !rule.enabled);
        let (mut visibility, uses) = off.map_or((None, Vec::new()), |rule| {
            (Some("off".to_owned()), vec![rule.source.clone()])
        });
        if group == Group::CodexBundledSkills && self.bundled_off {
            visibility = Some("off".to_owned());
        }
        let fields = head.fields(&NOT_FIELDS);
        let manual_only = discovery::manual_only(dir, self.b);
        self.items.push(Item {
            id: ids::id('i', &["codexSkill", &Builder::key(&file)]),
            group,
            source,
            plugin: plugin.map(|p| p.item.clone()),
            detail: Detail::Skill(Skill {
                diagnostic,
                blocked_by_policy: false,
                description,
                // In Codex, type `$` followed by a skill name to use it (see
                // <https://learn.chatgpt.com/docs/build-skills>). Here `$` is literal and `{name}`
                // supplies the name.
                command: format!("${name}"),
                fields,
                manual_only,
                claude_only: false,
                folder: tree,
                visibility,
                uses,
                replaced_by: None,
            }),
            name,
            file: id,
            lines: None,
        });
    }

    /// Lists one custom prompt per `.md` file directly under `~/.codex/prompts` (see
    /// <https://learn.chatgpt.com/docs/custom-prompts>). Shows the invocation as `/prompts:<name>`
    /// followed by `argument-hint` if the front matter provides one.
    fn prompts(&mut self, dir: &Path) {
        for path in self.b.files_in(dir, "md") {
            let id = self.b.file(&path);
            let head = frontmatter::read(self.b, &id);
            let name = path
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            // Take `argument-hint` exactly as written on this line. YAML treats `[env]` as a list,
            // but we need the literal text.
            let command = match head.written("argument-hint") {
                Some(hint) => format!("/prompts:{name} {hint}"),
                None => format!("/prompts:{name}"),
            };
            let fields = head.fields(&NOT_FIELDS);
            self.items.push(Item {
                id: ids::id('i', &["codexPrompt", &Builder::key(&path)]),
                group: Group::CodexPrompts,
                source: Source::User,
                plugin: None,
                detail: Detail::Skill(Skill {
                    diagnostic: None,
                    blocked_by_policy: false,
                    description: head.text("description"),
                    command,
                    fields,
                    manual_only: true,
                    claude_only: false,
                    folder: None,
                    visibility: None,
                    uses: Vec::new(),
                    replaced_by: None,
                }),
                name,
                file: id,
                lines: None,
            });
        }
    }
}

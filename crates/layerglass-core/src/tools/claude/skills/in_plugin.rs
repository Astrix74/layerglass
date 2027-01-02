//! Plugin skills come from `skills/` plus any paths in the manifest. Commands come from `commands/`
//! or the locations the manifest specifies in its place (see "Skills" and "Commands" in
//! plugins/components and "How each key combines with its default location" in
//! plugins/manifest-reference).
//!
//! The tool and project pages share these rules for reading plugins.
//!
//! Official documentation: <https://code.claude.com/docs/en/plugins/components> ("Skills" and
//! "Commands") and <https://code.claude.com/docs/en/plugins/manifest-reference> (`commands` and
//! "How each key combines with its default location").

use std::path::{Path, PathBuf};

use super::{Origin, Reader, folder_name};
use crate::format::json::Node;
use crate::format::markdown;
use crate::fs::paths;
use crate::model::ids;
use crate::model::{Detail, Group, Item, Skill};
use crate::tools::claude::plugins::{Declared, Part, Plugin, inside};

impl Reader<'_, '_> {
    /// Reads listed paths and the default `skills/` directory under `root`. Skips that directory
    /// when a marketplace root entry sets `skills`. If no paths resolve and the directory is
    /// absent, tries `SKILL.md` at the plugin root.
    pub(super) fn plugin_skills(&mut self, plugin: &Plugin, root: &Path) {
        let origin = Origin::in_plugin(plugin);
        // Paths listed under `skills` in the manifest and marketplace entry.
        let listed: Vec<PathBuf> = plugin
            .declared()
            .flat_map(|d| d.parts("skills", root))
            .filter_map(|part| match part {
                Part::Path(path) => Some(path),
                Part::Inline(..) => None,
            })
            .collect();
        // When a marketplace entry uses the marketplace root as the plugin and lists skills, load
        // only the listed skills.
        let only_listed = plugin
            .entry
            .as_ref()
            .is_some_and(|e| e.source_is_root() && e.sets("skills"));
        let default = root.join("skills");
        if !only_listed {
            self.skills_in(&default, &origin, &[]);
        }
        for dir in &listed {
            // A listed directory can define one skill or contain several skill directories.
            if paths::real_file(&dir.join(super::SKILL_FILE)).is_some() {
                self.skill_folder(dir, &folder_name(dir), &origin);
            } else {
                self.skills_in(dir, &origin, &[]);
            }
        }
        if listed.is_empty() && paths::real_dir(&default).is_none() {
            // Without a front matter name, a marketplace install uses the cache directory name,
            // which can be a version number (see "Skills" in plugins/components).
            self.skill_folder(root, &folder_name(root), &origin);
        }
    }

    /// Reads commands for `plugin` in directory `root`. If the manifest specifies `commands`, skips
    /// `commands/`. The manifest can give a path, a list, or a mapping from names to files or
    /// inline text (see `commands` in plugins/manifest-reference).
    pub(super) fn plugin_commands(&mut self, plugin: &Plugin, root: &Path) {
        let origin = Origin::in_plugin(plugin);
        if !plugin.declared().any(|d| d.sets("commands")) {
            self.commands_in(&root.join("commands"), &origin);
            return;
        }
        for declared in plugin.declared() {
            for part in declared.parts("commands", root) {
                match part {
                    // For a directory, read each command file in it.
                    Part::Path(path) if paths::real_dir(&path).is_some() => {
                        self.commands_in(&path, &origin);
                    }
                    // For a single file, use its file name.
                    Part::Path(path) => {
                        let name = path
                            .file_stem()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.add(&path, None, &name, Group::Commands, &origin);
                    }
                    // A mapping from names to commands.
                    Part::Inline(..) => self.commands_map(declared, plugin, root, &origin),
                }
            }
        }
    }

    /// Reads `commands` as a mapping. Each name points to a file via `source` or defines the
    /// command inline in the manifest. `declared` is the manifest or marketplace entry containing
    /// the mapping, and `root` is the plugin directory.
    fn commands_map(&mut self, declared: &Declared, plugin: &Plugin, root: &Path, origin: &Origin) {
        let Some(read) = declared.opened.json() else {
            return;
        };
        for m in declared.map("commands") {
            // Skip paths that lead outside the plugin directory.
            if let Some(source) = m.value.get("source").and_then(Node::as_str) {
                if let Some(path) = inside(root, source) {
                    self.add(&path, None, &m.name, Group::Commands, origin);
                }
                continue;
            }
            // The command is defined inline in the manifest.
            let hint = read.text(m.value.get("argumentHint"));
            let name = read.mask.name(m);
            // The front matter determines who can use the command. Borrow the fields to check
            // before moving them into the item.
            let fields = read.fields(&m.value, &["description", "argumentHint"]);
            let (manual_only, claude_only) = markdown::invocation(&fields);
            self.items.push(Item {
                id: ids::id('i', &["skill", &plugin.id, &m.name]),
                group: Group::Commands,
                source: origin.source,
                plugin: Some(plugin.item.clone()),
                file: read.file.to_owned(),
                lines: Some(read.lines_of(m)),
                detail: Detail::Skill(Skill {
                    diagnostic: None,
                    blocked_by_policy: false,
                    description: read.text(m.value.get("description")),
                    command: origin.command(&name, hint.as_deref()),
                    fields,
                    manual_only,
                    claude_only,
                    folder: None,
                    visibility: None,
                    uses: Vec::new(),
                    replaced_by: None,
                }),
                name,
            });
        }
    }
}

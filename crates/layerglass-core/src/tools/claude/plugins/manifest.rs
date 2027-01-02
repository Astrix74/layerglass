//! A plugin declares its components in its `plugin.json` manifest and its entry in
//! `marketplace.json`. The entry accepts the same fields as the manifest. Component paths must stay
//! inside the plugin directory to load.
//!
//! When reading plugins, `plugins/mod.rs` reads these sources with `Declared::manifest` and
//! `Declared::entry`. Readers for skills, MCP, hooks, output styles, subagents, dynamic workflows,
//! and code intelligence then use `parts` to get the files a key points to or its inline content.
//!
//! See <https://code.claude.com/docs/en/plugins/manifest-reference> ("Component path forms", "Path
//! rules", "How entry fields combine with plugin.json", and "Containment and existence") and
//! <https://code.claude.com/docs/en/plugins/loading> ("Paths that escape the plugin directory").

use std::path::{Path, PathBuf};

use crate::format::json::{self, Json, Node, Step};
use crate::fs::paths;
use crate::reading::{Builder, Opened};

/// A plugin with `plugin.json` fails to load if its marketplace entry sets `strict: false` and any
/// of these keys (see "How entry fields combine with plugin.json" in plugins/manifest-reference).
const CONFLICTING_KEYS: [&str; 6] = [
    "commands",
    "agents",
    "skills",
    "hooks",
    "outputStyles",
    "themes",
];

/// A manifest or marketplace entry. Holds the open file so the reader can inspect it while
/// registering other files, since `Opened` doesn't borrow `Builder`.
#[derive(Clone)]
pub(crate) struct Declared {
    /// The containing file, either `plugin.json` or `marketplace.json`.
    pub opened: Opened,
    /// The entry's index in the marketplace's `plugins` list, or `None` for a `plugin.json`
    /// manifest that occupies the whole file.
    place: Option<usize>,
}

/// What a manifest key specifies, either a path or an inline value with its location in the file.
pub(crate) enum Part<'a> {
    /// A full path that stays inside the plugin directory.
    Path(PathBuf),
    /// An inline object and the steps leading to it from the top of the file.
    Inline(&'a Node, Vec<Step>),
}

impl Declared {
    /// Returns `.claude-plugin/plugin.json` from the plugin directory `root` only if the file
    /// exists and parses as JSON.
    pub(crate) fn manifest(root: &Path, b: &mut Builder) -> Option<Self> {
        let path = root.join(".claude-plugin/plugin.json");
        paths::real_file(&path)?;
        let id = b.file(&path);
        let opened = b.open(&id)?;
        opened.loaded.node()?;
        Some(Self {
            opened,
            place: None,
        })
    }

    /// Returns the plugin entry named `name` in the open marketplace file `opened`, or `None` if
    /// absent.
    pub(crate) fn entry(opened: &Opened, name: &str) -> Option<Self> {
        let node = opened.loaded.node()?;
        let Json::Array(list) = &node.get("plugins")?.value else {
            return None;
        };
        let place = list
            .iter()
            .position(|e| e.get("name").and_then(Node::as_str) == Some(name))?;
        Some(Self {
            // Cloning `Opened` adds a reference without copying file contents.
            opened: opened.clone(),
            place: Some(place),
        })
    }

    /// The manifest or entry object itself. A manifest occupies the whole file, and an entry is one
    /// item in the `plugins` list.
    pub(crate) fn node(&self) -> Option<&Node> {
        let root = self.opened.loaded.node()?;
        let Some(place) = self.place else {
            return Some(root);
        };
        let Json::Array(list) = &root.get("plugins")?.value else {
            return None;
        };
        list.get(place)
    }

    /// A field and its full path through the original file's structure, including the marketplace
    /// entry's array index.
    pub(super) fn field(&self, key: &str) -> Option<(&Node, Vec<Step>)> {
        let value = self.node()?.get(key)?;
        let mut path = self.path();
        path.push(Step::Name(key.to_owned()));
        Some((value, path))
    }

    /// Prefers theme and monitor declarations under experimental and also accepts the old top-level
    /// form. The Fields table in plugins/manifest-reference lists both forms.
    pub(super) fn experimental(&self, key: &str) -> Option<(&Node, Vec<Step>)> {
        self.field("experimental")
            .and_then(|(node, mut path)| {
                let value = node.get(key)?;
                path.push(Step::Name(key.to_owned()));
                Some((value, path))
            })
            .or_else(|| self.field(key))
    }

    /// The original unmasked string value for a key, or `None` for other types.
    fn text(&self, key: &str) -> Option<String> {
        self.node()?.get(key)?.as_str().map(str::to_owned)
    }

    /// The value of `name`, excluding empty strings.
    pub(crate) fn name(&self) -> Option<String> {
        self.text("name").filter(|n| !n.is_empty())
    }

    /// The value of `version`.
    pub(crate) fn version(&self) -> Option<String> {
        self.text("version")
    }

    /// The `true` or `false` value of `defaultEnabled`, or `None` if absent or nonboolean.
    pub(crate) fn default_enabled(&self) -> Option<bool> {
        match self.node()?.get("defaultEnabled")?.value {
            Json::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// Returns the directory under the marketplace directory `place` that the entry's `source`
    /// points to when it's a path. Follows the syntax rules of `inside` and requires even symbolic
    /// links to resolve within the marketplace. For plugin components, `inside` allows climbing two
    /// levels so plugins in the same marketplace can link to one another. Here `place` is the
    /// marketplace itself, so climbing higher would leave its directory.
    pub(crate) fn relative_source(&self, place: &Path) -> Option<PathBuf> {
        let path = inside(place, &self.text("source")?)?;
        let real = paths::follow(&path)?;
        real.starts_with(paths::follow(place)?).then_some(path)
    }

    /// Whether the plugin occupies the marketplace root, with `source` set to `.` or `./` (see "How
    /// entry fields combine with plugin.json" in plugins/manifest-reference).
    pub(crate) fn source_is_root(&self) -> bool {
        self.place.is_some() && matches!(self.text("source").as_deref(), Some("." | "./"))
    }

    /// Checks whether this entry would conflict with a neighboring `plugin.json` by setting
    /// `strict` to `false` and specifying a key in `CONFLICTING_KEYS`. The caller checks whether
    /// the plugin actually has a `plugin.json`.
    pub(crate) fn conflicts_with_a_manifest(&self) -> bool {
        let strict = self.node().and_then(|n| n.get("strict"));
        matches!(strict.map(|s| &s.value), Some(Json::Bool(false)))
            && CONFLICTING_KEYS.iter().any(|key| self.sets(key))
    }

    /// Lists plugin dependencies in `name@marketplace` form. A dependency can be `name`,
    /// `name@marketplace`, or an object with `name` and optional `marketplace` (see `dependencies`
    /// in plugins/manifest-reference). If omitted, the marketplace defaults to `own_marketplace`,
    /// the marketplace of the plugin declaring the dependency.
    pub(crate) fn dependencies(&self, own_marketplace: &str) -> Vec<String> {
        let list = self.node().and_then(|n| n.get("dependencies"));
        let Some(Json::Array(list)) = list.map(|l| &l.value) else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|dep| {
                let (name, market) = match dep.as_str() {
                    Some(written) => match written.rsplit_once('@') {
                        Some((name, market)) => (name, Some(market)),
                        None => (written, None),
                    },
                    None => (
                        dep.get("name")?.as_str()?,
                        dep.get("marketplace").and_then(Node::as_str),
                    ),
                };
                Some(format!("{name}@{}", market.unwrap_or(own_marketplace)))
            })
            .collect()
    }

    /// Returns paths and inline objects in declaration order, whether listed or given singly.
    /// `inside` checks containment relative to the plugin directory `root` but can return a missing
    /// path (see "Containment and existence" in plugins/manifest-reference).
    pub(crate) fn parts(&self, key: &str, root: &Path) -> Vec<Part<'_>> {
        let mut out = Vec::new();
        let Some(node) = self.node().and_then(|n| n.get(key)) else {
            return out;
        };
        let mut here = self.path();
        here.push(Step::Name(key.to_owned()));
        // Record the index of each list element. Treat a single value as one item.
        let list: Vec<(&Node, Vec<Step>)> = match &node.value {
            Json::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let mut path = here.clone();
                    path.push(Step::Place(i));
                    (item, path)
                })
                .collect(),
            _ => vec![(node, here)],
        };
        for (part, path) in list {
            match &part.value {
                Json::String(written) => {
                    if let Some(found) = inside(root, written) {
                        out.push(Part::Path(found));
                    }
                }
                Json::Object(_) => out.push(Part::Inline(part, path)),
                _ => {}
            }
        }
        out
    }

    /// The object's location in the file. A manifest spans the file and needs no steps. A
    /// marketplace entry uses its index in the `plugins` list.
    fn path(&self) -> Vec<Step> {
        self.place.map_or_else(Vec::new, |place| {
            vec![Step::Name("plugins".to_owned()), Step::Place(place)]
        })
    }

    /// Whether the object contains `key`, regardless of its value.
    pub(crate) fn sets(&self, key: &str) -> bool {
        self.node().and_then(|n| n.get(key)).is_some()
    }

    /// Returns each entry under a map key such as `commands`, or an empty list for other types.
    pub(crate) fn map(&self, key: &str) -> Vec<&json::Member> {
        self.node()
            .and_then(|n| n.get(key))
            .and_then(Node::members)
            .map(json::last_members)
            .unwrap_or_default()
    }
}

/// Checks a component path relative to the plugin directory `root`. The path must start with `./`
/// or be `.` for the directory itself. The written path must stay inside the plugin directory.
/// Symbolic links must also stay inside, except that plugins in the same marketplace can link to
/// one another (see "Paths that escape the plugin directory" in plugins/loading). We assume the
/// marketplace is two levels up because its plugins share that directory both in the cache and in
/// the marketplace itself. Backslashes are invalid on macOS (same section). Returns the joined path
/// with symbolic links intact, or `None` for an invalid path.
pub(crate) fn inside(root: &Path, written: &str) -> Option<PathBuf> {
    if written.contains('\\') || !(written == "." || written.starts_with("./")) {
        return None;
    }
    // First normalize `..` in the written path and check whether it escapes.
    let path = paths::normalize(&root.join(written));
    if !path.starts_with(paths::normalize(root)) {
        return None;
    }
    // Then follow symbolic links to check the actual destination.
    let real = paths::follow(&path)?;
    let real_root = paths::follow(root)?;
    // The marketplace directory is two levels above the plugin directory.
    let market = real_root
        .parent()
        .and_then(Path::parent)
        .unwrap_or(&real_root);
    real.starts_with(market).then_some(path)
}

#[cfg(test)]
#[path = "../../../../tests/unit/tools/claude/plugins/manifest.rs"]
mod tests;

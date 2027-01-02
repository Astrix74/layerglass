//! Plugin sources, manifests, switches, and precedence for duplicate IDs. Plugins can be native
//! with an `openclaw.plugin.json` manifest or bundles in Codex, Cursor, Claude Code, or Agent
//! Plugins format. Plugins installed by command are recorded in a database. Layerglass checks only
//! fixed and configured directories here. [`contents`] registers plugin skills, commands, hooks,
//! and servers for comparison with other sources.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts>
/// Plugin contents.
pub(super) mod contents;
/// Checks entry points and read access to plugins.
mod entries;
/// Identifies plugin formats.
mod format;
/// Allow and deny lists and switches.
mod policy;
/// Finds plugin directories in each source.
mod search;
/// MCP servers and language servers supplied by plugins.
pub(super) mod servers;

pub(super) use self::format::Format;
use self::format::{Kind, NATIVE, detect};
use self::policy::{Place, Policy};
use self::search::{Folder, holder};
pub(super) use self::search::{Plugins, strict};
use super::includes::Config;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{At, Discovery, Fact, declarations::described, json::Document};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

/// The state, reason, and related file.
pub(super) type Verdict = (State, Reason, Option<usize>);

/// A plugin.
#[derive(Clone)]
pub(super) struct Plugin {
    pub folder: PathBuf,
    pub format: Format,
    /// The ID with the manifest's original capitalization.
    pub id: String,
    /// The manifest's file ID and contents. Claude Code bundles may omit the manifest.
    pub manifest: Option<(usize, Rc<Document>)>,
    /// The result when the plugin is unavailable. Its contents are also unavailable.
    pub closed: Option<Verdict>,
    /// Applies only to agents in this workspace.
    pub workspace: Option<usize>,
    pub scope: Scope,
    /// The source determines precedence for matching IDs.
    place: Place,
}

impl Plugin {
    /// The manifest's file ID.
    pub(super) fn file(&self) -> Option<usize> {
        self.manifest.as_ref().map(|(file, _)| *file)
    }

    /// A field in the manifest.
    pub(super) fn field(&self, key: &str) -> Option<&Value> {
        self.manifest.as_ref()?.1.data.get(key)
    }

    /// Looks up a location by field name in the manifest.
    pub(super) fn location(&self, pointer: &str) -> At {
        self.manifest
            .as_ref()
            .map_or(At::File, |(_, doc)| doc.at_pointer(pointer))
    }
}

/// Records why a manifest went unused, using the plugin directory name. Preserves any result
/// already recorded while reading it.
fn note(
    scan: &mut Discovery<'_>,
    file: usize,
    state: State,
    reason: Reason,
    related: Option<usize>,
) {
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
    }
    if !scan.catalog.files[file].facts.is_empty() {
        return;
    }
    let name = match holder(&scan.catalog.paths[file]) {
        Some((folder, _)) => folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        None => scan.catalog.entry_name(file),
    };
    let mut fact = Fact::new(Category::Plugins, &name, state, reason, None);
    fact.related = related.map(|file| file as u32);
    scan.record(file, fact);
}

/// Evaluates each plugin and compares plugins with the same ID. Returns them in OpenClaw order,
/// starting with explicitly configured directories, followed by workspaces and finally the
/// configuration directory.
pub(super) fn settle(scan: &mut Discovery<'_>, plugins: Plugins, config: &Config) -> Vec<Plugin> {
    let policy = Policy::new(&config.root);
    let mut folders = plugins.folders;
    folders.sort_by_key(|folder| folder.place);
    let mut list: Vec<Plugin> = folders
        .iter()
        .filter_map(|folder| judge(scan, folder, &policy))
        .flatten()
        .collect();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (n, plugin) in list.iter().enumerate() {
        if !matches!(
            plugin.closed,
            Some((
                _,
                Reason::MissingEntry | Reason::UnsafePermissions | Reason::InvalidDeclaration,
                _
            ))
        ) {
            groups.entry(plugin.id.to_lowercase()).or_default().push(n);
        }
    }
    for group in groups.values() {
        compare(&mut list, group);
    }
    for plugin in &list {
        let Some(file) = plugin.file() else {
            continue;
        };
        let location = plugin.location("/id").or_else(|| plugin.location("/name"));
        let (state, reason) = (State::Selected, Reason::DeclaredHere);
        let mut fact = Fact::new(
            Category::Plugins,
            &plugin.id,
            state,
            reason,
            location.field(),
        );
        let text = plugin.field("description").and_then(Value::as_str);
        fact.description = text.and_then(described);
        if let Some((state, reason, related)) = plugin.closed {
            fact.set(state, reason, related);
        }
        scan.catalog.files[file].plugin_root = Some(plugin.folder.clone());
        // Agent Plugins IDs are already lowercase slugs.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts#L276-L282>
        if plugin.format == Format::Agent {
            scan.catalog.files[file].plugin_data = scan
                .home
                .map(|home| home.join("plugin-data").join(&plugin.id));
        }
        scan.record(file, fact);
    }
    // Entry points in one package share a manifest. Register its contents only once, preferring an
    // enabled entry point.
    list.dedup_by(|later, first| {
        if first.folder != later.folder {
            return false;
        }
        if first.closed.is_some() && later.closed.is_none() {
            std::mem::swap(first, later);
        }
        true
    });
    list
}

/// Identifies a directory and reads its manifest. Returns nothing if the directory isn't a plugin
/// or the manifest is unusable.
fn judge(scan: &mut Discovery<'_>, folder: &Folder, policy: &Policy) -> Option<Vec<Plugin>> {
    let (format, entries) = match detect(scan, &folder.path, &folder.manifests) {
        Kind::Plugin(format, entries) => (format, entries),
        other => {
            for &file in &folder.manifests {
                let native = scan.catalog.paths[file].ends_with(NATIVE);
                let (state, reason) = match other {
                    Kind::Broken => (State::Invalid, Reason::InvalidDeclaration),
                    _ if native => (State::Invalid, Reason::MissingEntry),
                    _ => (State::Disabled, Reason::NotRead),
                };
                note(scan, file, state, reason, None);
            }
            return None;
        }
    };
    let path = folder.path.join(format.manifest());
    let mut manifests = folder.manifests.iter().copied();
    let chosen = manifests.find(|&file| scan.catalog.paths[file] == path);
    for &file in &folder.manifests {
        if Some(file) != chosen {
            let (state, reason) = match chosen {
                Some(_) => (State::Overridden, Reason::IgnoredCompatibilityFile),
                None => (State::Disabled, Reason::NotRead),
            };
            note(scan, file, state, reason, chosen);
        }
    }
    let manifest = match chosen {
        Some(file) if scan.catalog.files[file].problem.is_some() => {
            scan.incomplete_source(file);
            return None;
        }
        Some(file) => Some((file, Rc::new(scan.json(file)?))),
        // Only Claude Code bundles can omit the manifest. An unreadable manifest still counts as
        // present.
        None if format == Format::Claude && paths::missing(&path) => None,
        None => return None,
    };
    let mut plugin = Plugin {
        folder: folder.path.clone(),
        format,
        id: String::new(),
        manifest,
        closed: None,
        workspace: folder.workspace,
        scope: folder.scope,
        place: folder.place,
    };
    let Some(id) = identify(&plugin) else {
        let file = plugin.file()?;
        note(scan, file, State::Invalid, Reason::InvalidDeclaration, None);
        return None;
    };
    plugin.id = id;
    Some(entries::expand(scan, plugin, entries, policy))
}

/// Determines the plugin ID. Native manifests require an ID and a settings schema. Agent Plugins
/// require a name. Other formats can fall back to the directory name.
fn identify(plugin: &Plugin) -> Option<String> {
    let text = |key: &str| {
        let text = plugin.field(key)?.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    match plugin.format {
        Format::Native => {
            text("id").filter(|_| plugin.field("configSchema").is_some_and(Value::is_object))
        }
        Format::Agent => text("name").map(|name| slug(&name)),
        _ => {
            let fallback = plugin.folder.file_name()?.to_string_lossy().into_owned();
            Some(slug(&text("name").unwrap_or(fallback)))
        }
    }
}

/// Builds a bundle ID by lowercasing the name and replacing other characters with hyphens. Uses a
/// fixed name if no usable characters remain.
fn slug(name: &str) -> String {
    let lower = name.to_lowercase();
    let parts: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        "bundle-plugin".to_owned()
    } else {
        parts.join("-")
    }
}

/// Checks whether the plugin provides only memory. Only the selected memory plugin is enabled.
fn only_memory(kind: Option<&Value>) -> bool {
    match kind {
        Some(Value::String(kind)) => kind == "memory",
        Some(Value::Array(kinds)) => matches!(&kinds[..], [kind] if kind == "memory"),
        _ => false,
    }
}

/// Compares plugins with the same ID in `group`, sorted in OpenClaw order. The first explicitly
/// configured plugin wins, followed by command-installed plugins and then workspace plugins.
/// Layerglass can't tell whether a plugin in the configuration directory was installed by command,
/// so its presence makes the result uncertain. Each workspace uses its own copy.
fn compare(list: &mut [Plugin], group: &[usize]) {
    let same = |a: &Plugin, b: &Plugin| {
        let real = |plugin: &Plugin| paths::real_dir(&plugin.folder);
        real(a).is_some() && real(a) == real(b)
    };
    let from = |list: &[Plugin], place| {
        let mut found = group.iter().copied();
        found.find(|&n| list[n].place == place)
    };
    if let Some(winner) = from(list, Place::Configured) {
        for &n in group {
            if n != winner && !same(&list[n], &list[winner]) {
                let related = list[winner].file();
                list[n].closed = Some((State::Overridden, Reason::HigherPriority, related));
            }
        }
        return;
    }
    for (i, &n) in group.iter().enumerate() {
        let (place, workspace) = (list[n].place, list[n].workspace);
        let earlier = group[..i]
            .iter()
            .find(|&&other| place == Place::Workspace && list[other].workspace == workspace);
        if let Some(&winner) = earlier {
            let related = list[winner].file();
            list[n].closed = Some((State::Overridden, Reason::HigherPriority, related));
            continue;
        }
        // Any copy in the configuration directory may have been installed by command.
        let rival = group.iter().find(|&&other| {
            other != n
                && (place == Place::Shared || list[other].place == Place::Shared)
                && !same(&list[n], &list[other])
        });
        if let Some(&rival) = rival
            && list[n].closed.is_none()
        {
            let related = list[rival].file();
            list[n].closed = Some((State::Unconfirmed, Reason::RuntimeRequired, related));
        }
    }
}

//! Tracks plugin sources, enabled states and contents. Layerglass registers plugin skills, commands
//! and subagents after personal and project entries. Plugins also supply hooks and MCP servers.
//! Project and personal MCP settings can override plugin servers. Project plugin directories
//! require trust and aren't explored here. See <https://zcode.z.ai/cn/docs/plugin> and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts>
/// Plugin files and commands declared in the manifest.
mod contents;
/// Manifest discovery and validation.
mod manifest;
/// Plugin switches.
mod policy;
/// Installation records.
mod records;
/// Finds all plugins.
mod sources;

pub(super) use contents::{Command, Written};
pub(super) use manifest::location;
pub(super) use policy::{current, migrated_switch};

use self::policy::Policy;
use super::configs::{Config, Loaded};
use super::extensions::Extensions;
use super::rules::read;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, declarations::described, json::Document};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

/// The marketplace for bundled plugins.
const OFFICIAL: &str = "zcode-plugins-official";

/// The state, reason, and deciding file when a plugin isn't used.
pub(super) type Verdict = (State, Reason, Option<usize>);

/// The plugin's source determines whether it's enabled by default.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A directory in the personal configuration. Plugins from this source are enabled by default.
    Folder,
    Official,
    Installed,
}

/// The plugin storage directory.
pub(super) struct Store {
    pub scope: Scope,
    pub dir: PathBuf,
}

/// A plugin whose manifest was found.
pub(super) struct Plugin {
    /// The name in the manifest. It forms part of the full names of skills, subagents, and servers.
    pub name: String,
    pub file: usize,
    pub folder: PathBuf,
    pub manifest: Document,
    pub options: Value,
    /// The decision for each item in the plugin when the plugin isn't enabled.
    pub closed: Option<Verdict>,
    /// The file with the switch that explicitly disables the plugin. Hooks use it to point back to
    /// the setting.
    pub switched_off: Option<usize>,
    pub hooks: Vec<Written>,
    /// Sources of MCP server declarations. Later sources take precedence.
    pub servers: Vec<Written>,
}

/// All plugins, in descending order of priority.
#[derive(Default)]
pub(super) struct Plugins {
    /// The shared directory for persistent plugin data. This field is set only when the actual
    /// storage location is known.
    data_root: Option<PathBuf>,
    pub list: Vec<Plugin>,
    pub commands: Vec<Command>,
    /// An unreadable record or a record of an enabled plugin that can't be found. The plugin could
    /// provide any kind of content.
    pub unread: Option<usize>,
    /// The first manifest found for each `name@marketplace` ID. ZCode skips later plugins with the
    /// same ID.
    first: HashMap<String, usize>,
}

/// Registers all plugin manifests and the files in each plugin. `configs` follows merge order, with
/// personal configuration first. `store` holds the plugin storage directory and is absent if its
/// location is unknown.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    store: Option<&Store>,
    personal: Option<&Config>,
    project: &[Config],
    extensions: &mut Extensions,
) -> Plugins {
    let mut plugins = Plugins {
        data_root: store.map(|store| store.dir.join("data")),
        ..Plugins::default()
    };
    let policy = Policy::new(personal.into_iter().chain(project));
    if let Some(config) = personal {
        plugins.folders(scan, config, &policy);
    }
    if let Some(store) = store {
        plugins.official(scan, store, &policy);
        plugins.installed(scan, store, &policy);
    }
    for n in 0..plugins.list.len() {
        plugins.contents(scan, n, extensions);
    }
    plugins
}

impl Plugins {
    /// Uses the ID of the plugin actually loaded when the plugin host starts the server.
    pub(super) fn official_cua(&self, file: usize) -> bool {
        self.first.iter().any(|(id, &source)| {
            source == file && id.eq_ignore_ascii_case("computer-use@zcode-plugins-official")
        })
    }

    /// Reads a manifest, records the decision for the plugin, and adds it to the list.
    fn add(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        folder: PathBuf,
        marketplace: &str,
        source: Source,
        policy: &Policy,
    ) {
        let manifest = match read(scan, file) {
            Loaded::Used(doc) => doc,
            // The manifest already records the reason for a syntax error.
            Loaded::Rejected(_) => return,
            Loaded::Unknown => {
                self.unread = self.unread.or(Some(file));
                return;
            }
        };
        let text = |key: &str| manifest.data.get(key).and_then(Value::as_str);
        let written = manifest::name(&manifest.data).map(str::to_owned);
        let name = written.unwrap_or_else(|| {
            let name = folder.file_name().unwrap_or_default();
            crate::redact::mask(&name.to_string_lossy())
        });
        let id = format!("{name}@{marketplace}");
        let mut fact = Fact::new(
            Category::Plugins,
            &name,
            State::Selected,
            Reason::DeclaredHere,
            manifest::location(&manifest, "/name").field(),
        );
        fact.value = text("version").and_then(described);
        fact.description = text("description").and_then(described);
        if let Some(key) = manifest::mistake(&manifest.data) {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            fact.at = manifest::location(&manifest, &format!("/{key}")).field();
        } else if source == Source::Official && policy.removed(&id) {
            // Uninstalling a bundled plugin only sets a marker. The same plugin can still run if
            // installed later from the marketplace.
            fact.set(State::Disabled, Reason::SwitchedOff, policy.personal);
        } else if let Some(&first) = self.first.get(&id) {
            fact.set(State::Overridden, Reason::HigherPriority, Some(first));
        } else {
            self.first.insert(id.clone(), file);
            if let Some((state, reason, related)) = policy.refuses(&id, source) {
                fact.set(state, reason, related);
            }
        }
        // Items inherit the plugin's status. Point to its manifest to explain the decision.
        let closed = match (fact.state, fact.reason) {
            (State::Selected, _) => None,
            (State::Invalid, _) => Some((State::Disabled, Reason::InvalidSibling, Some(file))),
            (state @ State::Overridden, reason) => {
                Some((state, reason, fact.related.map(|other| other as usize)))
            }
            (state, reason) => Some((state, reason, Some(file))),
        };
        let switched_off = if fact.reason == Reason::SwitchedOff {
            fact.related.map(|n| n as usize)
        } else {
            None
        };
        scan.catalog.files[file].plugin_root = Some(folder.clone());
        // The data directory uses the full plugin ID.
        // <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts#L239>
        scan.catalog.files[file].plugin_data = self
            .data_root
            .as_ref()
            .map(|root| root.join(data_name(&id)));
        scan.record(file, fact);
        self.list.push(Plugin {
            options: policy.options(&id),
            name,
            file,
            folder,
            manifest,
            closed,
            switched_off,
            hooks: Vec::new(),
            servers: Vec::new(),
        });
    }
}

/// ZCode replaces each UTF-16 code unit separately, so a supplementary character becomes two
/// hyphens.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/helpers.ts#L49-L51>
fn data_name(id: &str) -> String {
    id.encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(c) if c.is_ascii_alphanumeric() || b"_.@-".contains(&c) => char::from(c),
            _ => '-',
        })
        .collect()
}

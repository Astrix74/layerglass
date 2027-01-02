//! Finds plugins in directories from personal configuration, then plugins bundled with ZCode, then
//! marketplace installations. The first copy found takes precedence, so search order determines
//! priority. Older versions left in the cache don't appear in the manifest. ZCode doesn't load
//! them, so we omit them here.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/official-marketplace.ts>
//! and
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/marketplace.ts>
use super::super::configs::{Config, Loaded};
use super::super::configured::{HIDDEN, locate};
use super::super::rules::read;
use super::records::{Record, records};
use super::{OFFICIAL, Plugins, Policy, Source, Store, manifest};
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{At, Discovery, Fact, json::Document, references::MAX_INCLUDES};
use serde_json::Value;
use std::path::Path;

/// The bundled plugin manifest, relative to the plugin storage directory. It updates with the app.
const BUNDLED: &str = "marketplaces/zcode-plugins-official/bundled-marketplace.json";

/// The marketplace installation records, relative to the plugin storage directory.
const INSTALLED: &str = "installed_plugins.json";

/// The previous version and write marker retained during atomic replacement of the installation
/// records.
const BACKUP: &str = ".installed_plugins.json.backup";
const TRANSACTION: &str = ".installed_plugins.json.transaction.json";

/// ZCode assigns plugins from directories in personal configuration to this marketplace.
const INLINE: &str = "inline";

impl Plugins {
    /// Each entry in the personal configuration's `plugins.dirs` names one plugin directory and
    /// gets its own configuration row.
    pub(super) fn folders(&mut self, scan: &mut Discovery<'_>, config: &Config, policy: &Policy) {
        let Some(doc) = config.used() else {
            return;
        };
        let dirs = doc.data.pointer("/plugins/dirs").and_then(Value::as_array);
        let dirs = dirs.map(Vec::as_slice).unwrap_or_default();
        if dirs.len() > MAX_INCLUDES {
            scan.incomplete_source(config.file);
        }
        for (n, entry) in dirs.iter().take(MAX_INCLUDES).enumerate() {
            let Some(name) = entry.as_str() else {
                continue;
            };
            // ZCode treats `~` as a literal directory name here and doesn't expand it to the home
            // folder.
            let found = if name.starts_with('~') {
                Err(Reason::NotRead)
            } else {
                locate(scan, name)
            };
            let found = found.and_then(|(scope, dir)| {
                let first = scan.catalog.files.len();
                scan.layer(scope, dir.clone());
                let own = dir.file_name().unwrap_or_default().to_string_lossy();
                let file = manifest::find(scan, &own).ok_or(Reason::IncompleteSource)?;
                scan.declared_by(first, config.file);
                Ok((dir, file))
            });
            let (state, reason) = match &found {
                Ok(_) => (State::Selected, Reason::DeclaredHere),
                Err(Reason::NotRead) => (State::Disabled, Reason::NotRead),
                Err(reason) => (State::Unconfirmed, *reason),
            };
            let fact = super::super::settings::directory(
                doc,
                Category::Plugins,
                n,
                Some(name),
                state,
                reason,
            );
            scan.record(config.file, fact);
            match found {
                Ok((folder, file)) => {
                    self.add(scan, file, folder, INLINE, Source::Folder, policy);
                }
                Err(_) if state == State::Unconfirmed => {
                    self.unread = self.unread.or(Some(config.file));
                }
                Err(_) => {}
            }
        }
    }

    /// Plugins bundled with ZCode. The manifest lists the directory for the current version.
    pub(super) fn official(&mut self, scan: &mut Discovery<'_>, store: &Store, policy: &Policy) {
        let Some((file, doc)) = self.record_file(scan, store, BUNDLED) else {
            return;
        };
        let version = doc.data.get("version").and_then(Value::as_u64);
        let listed = doc.data.get("manifest").filter(|value| value.is_object());
        let Some(listed) = listed.filter(|_| version == Some(1)) else {
            // ZCode falls back to scanning the cache directory. We can't tell here which plugins it
            // contains.
            self.unread = self.unread.or(Some(file));
            let wrong = if version == Some(1) {
                "manifest"
            } else {
                "version"
            };
            mistake(scan, file, wrong, doc.at(&[wrong]));
            return;
        };
        let entries = listed.get("plugins");
        if entries.is_some_and(|value| !value.is_array()) {
            mistake(scan, file, "plugins", doc.at(&["manifest", "plugins"]));
        }
        let entries = entries.and_then(Value::as_array);
        let cache = store.dir.join("cache").join(OFFICIAL);
        for (n, entry) in entries.into_iter().flatten().enumerate() {
            let text = |key: &str| entry.get(key).and_then(Value::as_str);
            let at = doc.at(&["manifest", "plugins", &n.to_string()]);
            let (Some(name), Some(path)) = (text("name"), text("cachePath")) else {
                mistake(scan, file, text("name").unwrap_or("plugins"), at);
                continue;
            };
            // The directory must be inside this plugin's own cache. ZCode skips paths elsewhere.
            let own = paths::normalize(&cache.join(name));
            let folder = paths::normalize(Path::new(path));
            if own == cache
                || !own.starts_with(&cache)
                || folder == own
                || !folder.starts_with(&own)
            {
                continue;
            }
            let record = Record {
                at,
                source: Source::Official,
                name: name.to_owned(),
                marketplace: OFFICIAL.to_owned(),
                folder,
            };
            self.recorded(scan, file, store, &record, policy);
        }
    }

    /// Plugins installed from the marketplace.
    pub(super) fn installed(&mut self, scan: &mut Discovery<'_>, store: &Store, policy: &Policy) {
        // ZCode prefers the backup while the writer is running. Layerglass can't tell whether the
        // writer is active, so a transaction marker makes it check both files and leave the choice
        // unconfirmed.
        // <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/atomic-directory.ts#L62-L89>
        scan.layer(store.scope, store.dir.clone());
        let marker = scan.register_file_index(TRANSACTION, Category::Plugins);
        if let Some(file) = marker {
            scan.record(
                file,
                Fact::new(
                    Category::Plugins,
                    TRANSACTION,
                    State::Unconfirmed,
                    Reason::RuntimeRequired,
                    None,
                ),
            );
        }
        let mut seen = std::collections::HashSet::new();
        let origins = marker.map(|_| self.first.clone());
        for name in [INSTALLED, BACKUP] {
            if name == BACKUP && marker.is_none() && !paths::missing(&store.dir.join(INSTALLED)) {
                break;
            }
            let Some((file, doc)) = self.record_file(scan, store, name) else {
                continue;
            };
            if let Some(origins) = &origins {
                self.first.clone_from(origins);
            }
            let start = self.list.len();
            for record in records(&doc, &store.dir) {
                let record = match record {
                    Ok(record) => record,
                    Err(wrong) => {
                        mistake(scan, file, &wrong.name, wrong.at);
                        continue;
                    }
                };
                if marker.is_none() || seen.insert(record.folder.clone()) {
                    self.recorded(scan, file, store, &record, policy);
                }
            }
            if let Some(marker) = marker {
                for plugin in &mut self.list[start..] {
                    if plugin.closed.is_none() {
                        plugin.closed = Some((
                            State::Unconfirmed,
                            Reason::RuntimeRequired,
                            Some(plugin.file),
                        ));
                        if let Some(fact) = scan.catalog.files[plugin.file].facts.last_mut() {
                            fact.set(State::Unconfirmed, Reason::RuntimeRequired, Some(marker));
                        }
                    }
                }
            }
        }
    }

    /// Registers and reads a record file. Returns no result if it's missing. If it can't be read,
    /// records that other plugins may exist.
    fn record_file(
        &mut self,
        scan: &mut Discovery<'_>,
        store: &Store,
        name: &str,
    ) -> Option<(usize, Document)> {
        scan.layer(store.scope, store.dir.clone());
        let file = scan.register_file_index(name, Category::Plugins)?;
        scan.catalog.files[file].quiet = true;
        match read(scan, file) {
            Loaded::Used(doc) => Some((file, doc)),
            Loaded::Rejected(_) => None,
            Loaded::Unknown => {
                self.unread = self.unread.or(Some(file));
                None
            }
        }
    }

    /// Registers a plugin listed in `file`. Identifies the plugin in the record if its manifest
    /// can't be found.
    fn recorded(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        store: &Store,
        record: &Record,
        policy: &Policy,
    ) {
        let source = record.source;
        let first = scan.catalog.files.len();
        let found = enter(scan, store, &record.folder)
            .and_then(|()| manifest::find(scan, &record.name).ok_or(Reason::IncompleteSource));
        scan.declared_by(first, file);
        let reason = match found {
            Ok(manifest) => {
                let folder = record.folder.clone();
                self.add(scan, manifest, folder, &record.marketplace, source, policy);
                return;
            }
            Err(reason) => reason,
        };
        let id = format!("{}@{}", record.name, record.marketplace);
        let verdict = policy.refuses(&id, source);
        if verdict.is_none() {
            self.unread = self.unread.or(Some(file));
        }
        let (state, reason, related) = verdict.unwrap_or((State::Unconfirmed, reason, None));
        let mut fact = Fact::new(
            Category::Plugins,
            &record.name,
            state,
            reason,
            record.at.clone(),
        );
        fact.related = related.map(|file| file as u32);
        scan.record(file, fact);
    }
}

/// Marks an error in the record.
fn mistake(scan: &mut Discovery<'_>, file: usize, name: &str, at: At) {
    let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
    scan.record(file, Fact::new(Category::Plugins, name, state, reason, at));
}

/// Switches to a plugin directory, usually inside the plugin storage directory. For plugins
/// installed elsewhere, reads only directories inside the home folder.
fn enter(scan: &mut Discovery<'_>, store: &Store, folder: &Path) -> Result<(), Reason> {
    if folder != store.dir && folder.starts_with(&store.dir) {
        scan.layer(store.scope, folder.to_path_buf());
        return Ok(());
    }
    let home = scan.roots.home.clone();
    let scope = scan.declared_folder(folder, &[(Scope::Configured, &home)], HIDDEN)?;
    scan.layer(scope, folder.to_path_buf());
    Ok(())
}

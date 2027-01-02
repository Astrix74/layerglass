//! Uses the local marketplace cache to determine whether a plugin supports the current operating
//! system and client.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/availability.ts#L195-L236>
use super::super::directories::register;
use super::Verdict;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};
use gix_index::hash;
use serde_json::Value;
use std::collections::HashMap;

/// The cache groups entries by marketplace source digest. Different marketplaces may impose
/// different restrictions on the same plugin.
#[derive(Default)]
pub(super) struct Availability {
    file: Option<usize>,
    sources: Option<HashMap<String, Value>>,
}

impl Availability {
    /// A missing cache places no restrictions on plugins. If a cache exists, checks the entire file
    /// first.
    pub(super) fn read(scan: &mut Discovery<'_>) -> Self {
        let Some(file) = register(scan, "plugins/availability.json", Category::Plugins) else {
            return Self::default();
        };
        scan.catalog.files[file].quiet = true;
        let mut cache = Self {
            file: Some(file),
            sources: None,
        };
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
        } else if let Some(doc) = scan.json(file) {
            match sources(doc.data) {
                Ok(sources) => cache.sources = Some(sources),
                Err(Reason::IncompleteSource) => scan.incomplete_source(file),
                Err(reason) => {
                    let fact = Fact::new(
                        Category::Plugins,
                        "availability.json",
                        State::Invalid,
                        reason,
                        None,
                    );
                    scan.record(file, fact);
                }
            }
        }
        cache
    }

    /// Older installation records with unknown sources must also match the package source. If
    /// several marketplaces are indistinguishable, Kimi disables the plugin.
    pub(super) fn verdict(&self, record: &Value, desktop: Option<bool>) -> Option<Verdict> {
        let file = self.file?;
        let field = |key: &str| record.get(key).and_then(Value::as_str);
        let origin = field("origin").unwrap_or("unknown");
        if origin == "custom" {
            return None;
        }
        let unknown = origin == "unknown";
        let id = field("catalogId").or_else(|| field("id").filter(|_| unknown))?;
        let incomplete = Some((State::Unconfirmed, Reason::IncompleteSource, Some(file)));
        let Some(sources) = &self.sources else {
            return incomplete;
        };
        let Ok(market) = field("marketplaceSource").map(source_key).transpose() else {
            return incomplete;
        };
        let mut entries: Vec<_> = sources
            .iter()
            .filter(|(source, _)| market.as_ref().is_none_or(|key| key == *source))
            .filter_map(|(_, plugins)| plugins.get(id))
            .collect();
        if entries.is_empty() {
            return None;
        }
        if unknown || entries.len() > 1 {
            let Ok(original) = field("originalSource").map(source_key).transpose() else {
                return incomplete;
            };
            let mut matching = Vec::new();
            for entry in entries {
                let artifact = if let Some(key) = entry["artifactSourceKey"].as_str() {
                    Some(key.to_owned())
                } else {
                    let Ok(key) = entry["artifactSource"].as_str().map(source_key).transpose()
                    else {
                        return incomplete;
                    };
                    key
                };
                if artifact.is_some() && artifact == original {
                    matching.push(entry);
                }
            }
            if unknown && matching.is_empty() {
                return None;
            }
            entries = matching;
        }
        let blocked = Some((State::Disabled, Reason::NotRead, Some(file)));
        let [entry] = entries.as_slice() else {
            return blocked;
        };
        let permits = |key: &str, item: &str| {
            entry[key]
                .as_array()
                .is_none_or(|list| list.iter().any(|x| x == item))
        };
        let host = match std::env::consts::OS {
            "macos" => "darwin",
            "windows" => "win32",
            other => other,
        };
        if !permits("platforms", host) {
            return blocked;
        }
        let cli = permits("clients", "cli");
        let gui = permits("clients", "desktop");
        match desktop {
            None if cli != gui => {
                Some((State::Unconfirmed, Reason::EntryPointRequired, Some(file)))
            }
            Some(true) if gui => None,
            None | Some(false) if cli => None,
            _ => blocked,
        }
    }
}

/// Older caches store the marketplace URL directly. Newer caches store the SHA-256 digest of the
/// URL after trimming leading and trailing whitespace.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/availability.ts#L34-L38>
fn source_key(source: &str) -> Result<String, Reason> {
    let text = source.trim();
    if let Some(hex) = text.strip_prefix("sha256:")
        && hex.len() == 64
        && hex
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Ok(text.to_owned());
    }
    let mut digest = hash::hasher(hash::Kind::Sha256);
    digest.update(text.as_bytes());
    digest
        .try_finalize()
        .map(|value| format!("sha256:{value}"))
        .map_err(|_| Reason::IncompleteSource)
}

/// Checks the cache version once, checks the types of each entry's timestamp and restrictions, then
/// normalizes each marketplace source key.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/availability.ts#L75-L127>
fn sources(mut cache: Value) -> Result<HashMap<String, Value>, Reason> {
    if cache["version"] != 1 {
        return Err(Reason::InvalidDeclaration);
    }
    let mut groups = HashMap::new();
    for (source, items) in cache
        .get_mut("sources")
        .and_then(Value::as_object_mut)
        .ok_or(Reason::InvalidDeclaration)?
    {
        for entry in items
            .as_object()
            .ok_or(Reason::InvalidDeclaration)?
            .values()
        {
            entry["checkedAt"]
                .as_str()
                .ok_or(Reason::InvalidDeclaration)?;
            for key in ["artifactSourceKey", "artifactSource"] {
                if let Some(value) = entry.get(key) {
                    value.as_str().ok_or(Reason::InvalidDeclaration)?;
                }
            }
            for key in ["clients", "platforms"] {
                if let Some(list) = entry.get(key)
                    && !list
                        .as_array()
                        .ok_or(Reason::InvalidDeclaration)?
                        .iter()
                        .all(Value::is_string)
                {
                    return Err(Reason::InvalidDeclaration);
                }
            }
        }
        groups.insert(source_key(source)?, items.take());
    }
    Ok(groups)
}

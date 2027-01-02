//! Identifies the plugin format and manifest for a directory. An entry point in `package.json`
//! always indicates a native plugin. Otherwise, Codex, Cursor, and Claude Code manifests take
//! precedence over a native manifest. If none exist, checks the Agent Plugins standard or Claude
//! Code's default directories.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-manifest.ts>
use super::entries::Entry;
use crate::fs::paths;
use crate::sources::{Discovery, text};
use serde_json::Value;
use std::path::Path;

pub(super) const NATIVE: &str = "openclaw.plugin.json";

/// The standard Agent Plugins manifest at the root of the plugin directory.
const AGENT: &str = "plugin.json";

/// The schema required for the Agent Plugins format. A mismatch still permits other formats.
const AGENT_SCHEMA: &str = "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json";

/// Native plugin entry files used when `package.json` specifies no entry point.
const ENTRIES: [&str; 4] = ["index.ts", "index.js", "index.mjs", "index.cjs"];

/// Without a manifest, any of these identifies a Claude Code bundle.
const CLAUDE_CONTENTS: [&str; 7] = [
    "skills",
    "commands",
    "agents",
    "hooks/hooks.json",
    ".mcp.json",
    ".lsp.json",
    "settings.json",
];

/// The plugin format determines which content to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Format {
    Native,
    Codex,
    Cursor,
    /// A Claude Code bundle, which may omit the manifest.
    Claude,
    /// A bundle that follows the Agent Plugins standard.
    Agent,
}

impl Format {
    /// The manifest path relative to the plugin directory.
    pub(super) fn manifest(self) -> &'static str {
        match self {
            Self::Native => NATIVE,
            Self::Codex => ".codex-plugin/plugin.json",
            Self::Cursor => ".cursor-plugin/plugin.json",
            Self::Claude => ".claude-plugin/plugin.json",
            Self::Agent => AGENT,
        }
    }
}

/// The result of identifying a directory.
#[derive(PartialEq, Eq)]
pub(super) enum Kind {
    Plugin(Format, Vec<Entry>),
    /// A malformed entry point list in `package.json` prevents the entire directory from loading.
    Broken,
    Nothing,
}

/// Identifies a directory. `manifests` contains the manifests registered inside it.
pub(super) fn detect(scan: &mut Discovery<'_>, folder: &Path, manifests: &[usize]) -> Kind {
    match package(folder) {
        Package::Entries(entries) => return Kind::Plugin(Format::Native, entries),
        Package::Broken => return Kind::Broken,
        Package::Silent => {}
    }
    let has = |name: &str| !paths::missing(&folder.join(name));
    let packs = [Format::Codex, Format::Cursor, Format::Claude];
    if let Some(format) = packs.into_iter().find(|format| has(format.manifest())) {
        return Kind::Plugin(format, vec![]);
    }
    let native = has(NATIVE);
    if !native && standard(scan, folder, manifests) {
        return Kind::Plugin(Format::Agent, vec![]);
    }
    if let Some(name) = ENTRIES.into_iter().find(|name| has(name)) {
        Kind::Plugin(
            Format::Native,
            vec![Entry {
                name: name.into(),
                runtime: Some(name.into()),
            }],
        )
    } else if !native && CLAUDE_CONTENTS.into_iter().any(has) {
        Kind::Plugin(Format::Claude, vec![])
    } else {
        Kind::Nothing
    }
}

/// Checks whether the top-level `plugin.json` is an Agent Plugins manifest.
fn standard(scan: &mut Discovery<'_>, folder: &Path, manifests: &[usize]) -> bool {
    let path = folder.join(AGENT);
    let file = manifests
        .iter()
        .find(|&&file| scan.catalog.paths[file] == path);
    let Some(&file) = file.filter(|&&file| scan.catalog.files[file].problem.is_none()) else {
        return false;
    };
    let doc = scan.json(file);
    doc.is_some_and(|doc| doc.data.get("$schema").and_then(Value::as_str) == Some(AGENT_SCHEMA))
}

/// How `package.json` declares `openclaw.extensions`.
enum Package {
    Entries(Vec<Entry>),
    /// Present but malformed or empty.
    Broken,
    /// Absent.
    Silent,
}

/// Reads the directory's `package.json`. Skips links that point outside the directory.
fn package(folder: &Path) -> Package {
    let path = folder.join("package.json");
    let inside = paths::real_file(&path)
        .zip(paths::real_dir(folder))
        .is_some_and(|(file, folder)| file.starts_with(folder));
    if !inside {
        return Package::Silent;
    }
    let Ok(doc) = serde_json::from_str::<Value>(&text::read(&path).text) else {
        return Package::Silent;
    };
    let own = match doc.get("openclaw") {
        None | Some(Value::Null) => return Package::Silent,
        Some(own) => own,
    };
    match (own.is_object(), own.get("extensions")) {
        (true, None | Some(Value::Null)) => Package::Silent,
        (true, Some(Value::Array(entries))) if !entries.is_empty() => {
            let runtime = own
                .get("runtimeExtensions")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty());
            if runtime.is_some_and(|items| items.len() != entries.len()) {
                return Package::Broken;
            }
            let mut paths = Vec::new();
            for (i, entry) in entries.iter().enumerate() {
                let Some(name) = entry.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    return Package::Broken;
                };
                let target = if let Some(items) = runtime {
                    let Some(target) = items[i].as_str().map(str::trim).filter(|s| !s.is_empty())
                    else {
                        return Package::Broken;
                    };
                    Some(target.to_owned())
                } else {
                    None
                };
                paths.push(Entry {
                    name: name.to_owned(),
                    runtime: target,
                });
            }
            Package::Entries(paths)
        }
        _ => Package::Broken,
    }
}

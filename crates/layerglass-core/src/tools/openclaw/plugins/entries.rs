//! Each native plugin entry point has its own ID and switch. Bundles are checked only at the root
//! directory.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts#L394>
use super::{
    Plugin, only_memory,
    policy::{Place, Policy},
};
use crate::fs::paths;
use crate::model::declaration::{Reason, State};
use crate::sources::Discovery;
use std::path::{Path, PathBuf};

/// An entry point declared in the package and its optional compiled file.
#[derive(PartialEq, Eq)]
pub(super) struct Entry {
    pub name: String,
    pub runtime: Option<String>,
}

/// Checks whether each entry point can load. Conflicting IDs are all unusable.
pub(super) fn expand(
    scan: &Discovery<'_>,
    plugin: Plugin,
    entries: Vec<Entry>,
    policy: &Policy,
) -> Vec<Plugin> {
    let root_ok = intact(&plugin.folder, &scan.roots.home);
    let memory = only_memory(plugin.field("kind"));
    let mut list = Vec::new();
    let mut ids = std::collections::HashMap::new();
    for i in 0..entries.len().max(1) {
        let mut item = plugin.clone();
        let entry = entries.get(i);
        if entries.len() > 1 {
            let stem = Path::new(&entries[i].name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            item.id = format!("{}/{stem}", plugin.id);
        }
        let issue = if !root_ok {
            Some(Reason::UnsafePermissions)
        } else if let Some(entry) = entry {
            match resolve(&plugin, entry) {
                None => Some(Reason::MissingEntry),
                Some(file) if !intact(&file, &scan.roots.home) => Some(Reason::UnsafePermissions),
                Some(_) => {
                    *ids.entry(item.id.clone()).or_insert(0) += 1;
                    None
                }
            }
        } else {
            None
        };
        item.closed = issue
            .map(|reason| (State::Disabled, reason, None))
            .or_else(|| {
                policy
                    .refuses(&item.id, item.place, memory)
                    .map(|source| (State::Disabled, Reason::SwitchedOff, source))
            });
        list.push(item);
    }
    for item in &mut list {
        if ids.get(&item.id).is_some_and(|&count| count > 1) {
            item.closed = Some((State::Invalid, Reason::InvalidDeclaration, None));
        }
    }
    list
}

/// Prefers an explicitly specified runtime file. For TypeScript entry points in the configuration
/// directory, looks for compiled output first.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/package-entry-resolution.ts#L324>
fn resolve(plugin: &Plugin, entry: &Entry) -> Option<PathBuf> {
    let folder = &plugin.folder;
    let root = paths::real_dir(folder)?;
    let local = |path: &Path| {
        let path = paths::normalize(&folder.join(path));
        path.starts_with(folder).then_some(path)
    };
    let file = |path: &Path| paths::real_file(&local(path)?).filter(|real| real.starts_with(&root));
    let source = local(Path::new(&entry.name))?;
    if let Some(runtime) = &entry.runtime {
        return file(Path::new(runtime));
    }
    let relative = source.strip_prefix(folder).ok()?;
    let ext = relative
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if plugin.place != Place::Workspace && matches!(ext.as_str(), "ts" | "tsx" | "mts" | "cts") {
        // https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/package-entrypoints.ts#L16
        let extensions = match ext.as_str() {
            "mts" => ["mjs", "js", "cjs"],
            "cts" => ["cjs", "js", "mjs"],
            _ => ["js", "mjs", "cjs"],
        };
        let dist = Path::new("dist");
        let mut candidates = Vec::new();
        if let Ok(src) = relative.strip_prefix("src") {
            candidates.push(dist.join(src));
        }
        candidates.push(dist.join(relative));
        candidates.push(relative.to_owned());
        for base in candidates {
            for ext in extensions {
                let candidate = base.with_extension(ext);
                if !paths::missing(&folder.join(&candidate)) {
                    return file(&candidate);
                }
            }
        }
    }
    file(relative)
}

/// OpenClaw accepts only paths owned by the current user or root and rejects world-writable paths.
/// Identifies the current user by the owner of the home folder.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts#L131>
#[cfg(unix)]
fn intact(path: &Path, home: &Path) -> bool {
    use crate::fs::read_scope::metadata;
    metadata(path).is_ok_and(|stat| {
        stat.st_mode & 0o002 == 0
            && (stat.st_uid == 0 || metadata(home).is_ok_and(|owner| owner.st_uid == stat.st_uid))
    })
}

/// Skips Unix permission checks on Windows.
#[cfg(windows)]
fn intact(_path: &Path, _home: &Path) -> bool {
    true
}

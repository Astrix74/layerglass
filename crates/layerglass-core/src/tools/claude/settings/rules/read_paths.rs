//! Filters the repository allow list one entry at a time against sandbox read restrictions. Expands
//! and compares paths as text only. See
//! <https://code.claude.com/docs/en/settings-reference#sandbox-filesystem-allowread>.
use super::{Rejections, Value, managed_only};
use crate::fs::paths;
use crate::model::{Scope, SettingExclusion, SettingTrust, Source};
use std::path::{Path, PathBuf};

const READ: &[&str] = &["sandbox", "filesystem", "allowRead"];
const WRITE: &[&str] = &["sandbox", "filesystem", "allowWrite"];
const BLOCK: &[&str] = &["permissions", "blockReadsOutsideWorkingDirectories"];
const PRESET: &[&str] = &["sandbox", "credentials", "preset"];

/// The user's switch to disable filesystem isolation has no effect when the administrator locks it
/// on.
fn blocked(layers: &[Value<'_>]) -> bool {
    let admin = layers.iter().find(|l| l.document.source == Source::Managed);
    if admin.and_then(|a| {
        a.at_path(&["sandbox", "filesystem", "allowManagedReadPathsOnly"])?
            .boolean()
    }) == Some(true)
    {
        return false;
    }
    let disabled = &["sandbox", "filesystem", "disabled"];
    let off = if let Some(a) = admin.filter(|a| managed_only::filesystem_kept(a).is_some()) {
        a.at_path(disabled).and_then(Value::boolean)
    } else {
        layers.iter().find_map(|l| l.at_path(disabled)?.boolean())
    };
    off != Some(true)
        && layers
            .iter()
            .any(|l| l.at_path(BLOCK).and_then(Value::boolean) == Some(true))
}

/// Checks whether the default credential locations are hidden. Setting `preset` to `none` in user
/// or managed settings leaves them visible. The managed value takes precedence. See
/// <https://code.claude.com/docs/en/settings-reference#sandbox-credentials-preset>.
fn credentials_hidden(layers: &[Value<'_>]) -> bool {
    layers
        .iter()
        .filter(|l| matches!(l.document.source, Source::Managed | Source::User))
        .find_map(|l| l.at_path(PRESET)?.text())
        != Some("none")
}

/// Checks repository-wide read and write restrictions before checking each read path. Preserves the
/// reason if the entire list is excluded.
pub(super) fn filter<'a>(
    layers: &mut [Value<'a>],
    rejected: &mut Rejections<'a>,
    required: Option<&[&str]>,
    home: &Path,
    root: &Path,
) {
    let block = blocked(layers);
    let protected = credentials_hidden(layers);
    let personal = home.join(".claude");
    let denied: Vec<_> = layers
        .iter()
        .filter(|l| matches!(l.document.source, Source::Managed | Source::User))
        .flat_map(|layer| {
            let denied = layer
                .at_path(&["sandbox", "filesystem", "denyRead"])
                .into_iter()
                .flat_map(|v| &v.items)
                .filter_map(Value::text);
            let credentials = layer
                .at_path(&["sandbox", "credentials", "files"])
                .into_iter()
                .flat_map(|v| &v.items)
                .filter(|entry| entry.get("mode").and_then(Value::text) == Some("deny"))
                .filter_map(|entry| entry.get("path")?.text());
            denied.chain(credentials)
        })
        .map(|p| expand(p, home, &personal))
        .collect();
    for layer in layers
        .iter_mut()
        .filter(|l| matches!(l.document.source, Source::Project | Source::Local))
    {
        if block && layer.document.tracking != SettingTrust::Satisfied {
            for path in [READ, WRITE] {
                if let state @ SettingTrust::Unknown { .. } = layer.document.tracking {
                    if let Some(value) = layer.at_path(path) {
                        rejected.insert(
                            (value.document.file, value.node.start),
                            SettingExclusion::Trust { state },
                        );
                    }
                } else {
                    managed_only::block(layer, path, BLOCK, rejected);
                }
                layer.remove(path);
            }
            continue;
        }
        let Some(original) = layer.at_path(READ) else {
            continue;
        };
        let mut kept = original.clone();
        let mut restricted = false;
        kept.items.retain(|item| {
            let Some(text) = item.text() else { return true };
            let path = expand(text, home, root);
            if protected && hidden(&path, home) {
                return false;
            }
            if required.is_some()
                && (paths::is_network(&path)
                    || base(text).contains(['*', '?', '['])
                    || denied.iter().any(|d| path.starts_with(d)))
            {
                restricted = true;
                return false;
            }
            true
        });
        if kept.items.len() == original.items.len() {
            continue;
        }
        if kept.items.is_empty() {
            if let Some(by) = required.filter(|_| restricted) {
                managed_only::block(layer, READ, by, rejected);
            } else {
                rejected.insert(
                    (original.document.file, original.node.start),
                    SettingExclusion::Scope {
                        allowed: vec![Scope::User, Scope::Managed],
                    },
                );
            }
            layer.remove(READ);
        } else {
            kept.original = false;
            layer.replace(READ, &kept, &kept);
        }
    }
}

/// A trailing recursive wildcard denotes the entire directory. Preserves the separator at the root.
fn base(text: &str) -> &str {
    let trimmed = text.trim_end_matches('/');
    let path = trimmed.strip_suffix("/**").unwrap_or(trimmed);
    if path.is_empty() && text.starts_with('/') {
        "/"
    } else {
        path
    }
}

/// Resolves relative paths against `dir`, which the caller sets to `~/.claude` for user and managed
/// restrictions or the project root for repository allowances. `~` always means `home`.
fn expand(text: &str, home: &Path, dir: &Path) -> PathBuf {
    let path = base(text);
    let absolute = if path == "~" {
        home.to_owned()
    } else if let Some(tail) = path.strip_prefix("~/") {
        home.join(tail.trim_start_matches('/'))
    } else {
        dir.join(path)
    };
    paths::normalize(&absolute)
}

/// Credentials hidden by default and exceptions for public SSH files. See
/// <https://code.claude.com/docs/en/sandbox-reference#credentials-hidden-by-default>.
fn hidden(path: &Path, home: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return false;
    };
    if let Ok(ssh) = relative.strip_prefix(".ssh") {
        return !(matches!(ssh.to_str(), Some("known_hosts" | "allowed_signers"))
            || ssh.components().count() == 1
                && ssh.to_str().is_some_and(|name| name.ends_with(".pub")));
    }
    [
        ".aws",
        ".config/gcloud",
        ".azure",
        ".okta",
        ".vault-token",
        ".terraform.d/credentials.tfrc.json",
        ".terraformrc",
        ".gnupg",
        ".claude/.credentials.json",
    ]
    .iter()
    .any(|p| relative.starts_with(p))
}

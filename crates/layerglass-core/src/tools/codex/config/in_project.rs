//! Splits the project's own `.codex/config.toml` into rows as usual and gives a reason for each key
//! that has no effect.
//!
//! `tools/codex/project.rs` calls this reader when reading a project. The result supplies the
//! configuration file tab on the project page.

use std::path::Path;

use super::{LayerKeys, rows::rows_of_file};
use crate::fs::paths::Roots;
use crate::model::{ConfigDomain, ConfigIgnored, Detail, Kind, KindId, Source};
use crate::reading::Builder;

/// Shows the project's configuration file as one card and gives a reason for each key that has no
/// effect. `dir` is the project directory, `id` identifies its `.codex/config.toml`, and `scope`
/// supplies the trust decision and the keys this file contributes. `others` holds the kinds already
/// read for this project so rows containing named items can list them.
pub(crate) fn in_project(
    roots: &Roots,
    dir: &Path,
    id: &str,
    scope: (bool, LayerKeys, &super::Effective),
    others: &[Kind],
    b: &mut Builder,
) -> Kind {
    let (trusted, keys, effective) = scope;
    let others: Vec<&Kind> = others.iter().collect();
    // Resolve relative paths in the file from the project's `.codex` directory.
    let folder = dir.join(".codex");
    let mut items = rows_of_file(
        roots,
        &folder,
        id,
        (
            Source::Project,
            ConfigDomain::Config,
            keys,
            Some(&effective.broker),
        ),
        &others,
        b,
    );
    for item in &mut items {
        // The first segment of the key is its top-level name.
        let top = item.name.split('.').next().unwrap_or("");
        if let Detail::ConfigKey(key) = &mut item.detail {
            // Explain the trust decision for this layer first, then identify the source of this
            // key. `rows_of_file` already marks keys a project can't set.
            if !trusted {
                key.ignored = Some(ConfigIgnored::Untrusted);
            } else if !keys.includes(top) {
                key.ignored = Some(ConfigIgnored::MainCheckoutHooks);
            }
        }
    }
    Kind {
        id: KindId::CodexConfig,
        files: vec![id.to_owned()],
        items,
        unread: b.is_broken(id).then(|| id.to_owned()).into_iter().collect(),
    }
}

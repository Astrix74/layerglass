//! How this setup's account and settings affect skills, including which claude.ai sync directory
//! applies and what `skillOverrides` specifies.
//!
//! Called by `kind` in `skills/mod.rs` and by `skills/in_project.rs` for the project page.
//!
//! Official documentation: <https://code.claude.com/docs/en/skills> ("Where synced skills load" and
//! "Override skill visibility from settings") and <https://code.claude.com/docs/en/settings>
//! ("Settings precedence").

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::fs::paths;
use crate::model::Use;
use crate::reading::Builder;
use crate::tools::claude::settings::{self, Effective, Files};

/// Returns the sync directory for the account signed in to this setup, or `None` if the account
/// can't be read or the directory is missing. `home` is this setup's directory.
///
/// Claude Code loads only skills previously synced by the same account (see "Where synced skills
/// load" in skills). The documentation doesn't specify the directory name. On 2026-11-04, this Mac
/// used `<organizationUuid>_<accountUuid>` from `oauthAccount` in the global configuration file,
/// with other accounts' directories alongside it.
pub(super) fn synced_folder(home: &Path, files: &Files, b: &Builder) -> Option<PathBuf> {
    let global = files.global.as_deref()?;
    let account = b.loaded(global)?.node()?.get("oauthAccount")?;
    let organization = account.get("organizationUuid")?.as_str()?;
    let user = account.get("accountUuid")?.as_str()?;
    let folder = home
        .join("skills/synced")
        .join(format!("{organization}_{user}"));
    paths::real_dir(&folder).map(|_| folder)
}

/// Checks whether the global configuration file is readable. If it is, we know who is signed in or
/// that no one is. A missing file also gives a definite answer because it means no one is signed
/// in.
pub(super) fn account_is_known(files: &Files, b: &Builder) -> bool {
    files
        .global
        .as_deref()
        .is_none_or(|global| b.loaded(global).is_some_and(|l| l.node().is_some()))
}

/// The value for each skill name in `skillOverrides` and the settings that specify it, with the
/// effective setting first.
pub(super) type Overrides = HashMap<String, (String, Vec<Use>)>;

/// Gets skill switches and their sources from the same effective settings. The tool and project
/// pages both use this entry point.
pub(super) fn overrides(effective: &Effective, b: &Builder) -> Overrides {
    effective
        .get(&["skillOverrides"])
        .into_iter()
        .flat_map(|value| &value.members)
        .filter_map(|member| {
            let opened = b.open(member.value.document.file)?;
            let value = opened.json()?.text(Some(member.value.node))?;
            let mut uses =
                settings::switch_uses(effective, "skillOverrides", &member.written.name, b);
            // The merged tree supplies the winning value. Higher-priority settings that didn't take
            // effect remain available for inspection after the effective source.
            if let Some(index) = uses
                .iter()
                .position(|source| source.file.as_deref() == Some(member.value.document.file))
            {
                uses[..=index].rotate_right(1);
            }
            Some((member.written.name.clone(), (value, uses)))
        })
        .collect()
}

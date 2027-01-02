//! Trust requirements for each local settings file. Checks saved project trust and the
//! configuration home exception first, then symbolic links and Git tracking. See
//! <https://code.claude.com/docs/en/permissions#when-your-local-settings-file-needs-trust>.

use std::path::Path;

use crate::model::SettingTrust;
use crate::reading::Builder;
use crate::tools::claude::project::Trust;

/// Checks whether settings.local.json at its original location can grant permissions. Only the
/// project reader supplies the path. On read failure, preserves the reason the status is unknown.
pub(super) fn local(dir: &Path, trust: Trust, path: &Path, b: &mut Builder) -> SettingTrust {
    if trust.own {
        return SettingTrust::Satisfied;
    }
    let configuration_home = b
        .config_dir
        .file_name()
        .is_some_and(|name| name == ".claude")
        && b.config_dir.parent() == Some(dir)
        && path == dir.join(".claude/settings.local.json");
    if configuration_home {
        return SettingTrust::Satisfied;
    }
    if !trust.covered() {
        return SettingTrust::Required;
    }
    tracking(path, b)
}

/// Treats the local file as repository-supplied if Git tracks it or its configuration directory is
/// a symbolic link. Preserves the specific reason if the index can't be read.
pub(super) fn tracking(path: &Path, b: &mut Builder) -> SettingTrust {
    let Some(folder) = path.parent() else {
        return SettingTrust::Unknown {
            reason: crate::model::LocalTrustIssue::Invalid,
        };
    };
    if crate::fs::disk::is_link(folder) {
        return SettingTrust::Required;
    }
    // `Builder` limits Git lookups and keeps tests within their temporary directories. For worktree
    // sources, use the settings file's actual location to find the index.
    match b.tracked(path) {
        Ok(true) => SettingTrust::Required,
        Ok(false) => SettingTrust::Satisfied,
        Err(reason) => SettingTrust::Unknown { reason },
    }
}

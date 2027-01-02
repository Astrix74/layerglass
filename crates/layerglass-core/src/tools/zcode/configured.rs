//! Expands directories specified in personal configuration. `skills.roots` adds skill directories,
//! and `storage.dir` relocates the storage directory containing subagents. Reads only regular
//! directories within the home folder or the current project and explains why it skips the rest.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/roots.ts>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/subagents/subagentStorage.ts>
use super::configs::Config;
use super::definitions::Gap;
use super::extensions::Extensions;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, references::MAX_INCLUDES};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Hidden directories that declared paths may pass through. All are known configuration
/// directories.
pub(super) const HIDDEN: &[&str] = &[".agents", ".claude", ".codex", ".config", ".zcode"];

/// The directory containing subagents and their state files.
pub(super) enum Storage {
    /// Unchanged and still in the personal configuration directory.
    Default,
    /// Moved to a readable directory.
    Moved(PathBuf),
    /// Moved to a location that can't be read or identified.
    Unreadable,
}

/// Registers directories in `skills.roots` in the order listed. They take precedence over all other
/// skill sources. Records unreadable directories as gaps because they could contain any skill.
pub(super) fn skill_roots(
    scan: &mut Discovery<'_>,
    config: &Config,
    extensions: &mut Extensions,
    gaps: &mut Vec<Gap>,
) {
    let Some(doc) = config.used() else {
        return;
    };
    let Some(roots) = doc.data.pointer("/skills/roots").and_then(Value::as_array) else {
        return;
    };
    if roots.len() > MAX_INCLUDES {
        scan.incomplete_source(config.file);
    }
    for (n, entry) in roots.iter().take(MAX_INCLUDES).enumerate() {
        let Some(name) = entry.as_str() else {
            continue;
        };
        let found = locate(scan, name);
        let (state, reason) = match &found {
            Ok(_) => (State::Selected, Reason::DeclaredHere),
            Err(reason) => (State::Unconfirmed, *reason),
        };
        let fact = super::settings::directory(doc, Category::Skills, n, Some(name), state, reason);
        scan.record(config.file, fact);
        match found {
            Ok((scope, dir)) => {
                let first = scan.catalog.files.len();
                scan.layer(scope, dir);
                extensions.skills(scan, "");
                scan.declared_by(first, config.file);
            }
            Err(_) => {
                scan.catalog.incomplete = true;
                gaps.push(Gap {
                    kind: Category::Skills,
                    id: None,
                    root: None,
                    plugin: None,
                    file: config.file,
                });
            }
        }
    }
}

/// Reads `storage.dir`. The command-line client ignores malformed configuration, but the desktop
/// client still uses the directory it specifies.
pub(super) fn storage(scan: &mut Discovery<'_>, config: &Config, default: &Path) -> Storage {
    const PATH: [&str; 2] = ["storage", "dir"];
    let doc = if scan.desktop == Some(true) {
        config.parsed()
    } else {
        config.used()
    };
    let Some((doc, name)) = doc.and_then(|doc| {
        let name = doc.data.pointer("/storage/dir")?.as_str()?.trim();
        (!name.is_empty()).then_some((doc, name))
    }) else {
        return Storage::Default;
    };
    let found = if scan.roots.resolve(name, Path::new("/")) == default {
        Ok(Storage::Default)
    } else if is_absolute(name) {
        locate(scan, name).and_then(|(scope, dir)| match scope {
            // Storage belongs to personal configuration. Access granted for the project can't
            // authorize reading it.
            Scope::Project => Err(Reason::OutsideScope),
            _ => Ok(Storage::Moved(dir)),
        })
    } else {
        // Relative directories depend on where ZCode starts.
        Err(Reason::EntryPointRequired)
    };
    if config.used().is_some() {
        let (state, reason) = match &found {
            Ok(_) => (State::Selected, Reason::DeclaredHere),
            Err(reason) => (State::Unconfirmed, *reason),
        };
        scan.record(
            config.file,
            Fact::new(
                Category::Settings,
                "storage.dir",
                state,
                reason,
                doc.at(&PATH),
            ),
        );
    }
    scan.catalog.incomplete |= found.is_err();
    found.unwrap_or(Storage::Unreadable)
}

/// Checks whether the path is independent of the startup directory.
fn is_absolute(name: &str) -> bool {
    name.starts_with("~/") || Path::new(name).is_absolute()
}

/// Checks a declared directory and returns its access scope. Relative paths use the current project
/// as their base. The Personal page has no such location.
pub(super) fn locate(scan: &mut Discovery<'_>, name: &str) -> Result<(Scope, PathBuf), Reason> {
    let home = scan.roots.home.clone();
    let base = match scan.project {
        Some(project) => project.to_path_buf(),
        None if is_absolute(name) => home.clone(),
        None => return Err(Reason::EntryPointRequired),
    };
    let dir = scan.roots.resolve(name, &base);
    let inside_project = scan
        .project
        .filter(|project| dir.starts_with(project))
        .map(Path::to_path_buf);
    let (scope, base) = match inside_project {
        Some(project) => (Scope::Project, project),
        None => (Scope::Configured, home),
    };
    scan.declared_folder(&dir, &[(scope, &base)], HIDDEN)?;
    Ok((scope, dir))
}

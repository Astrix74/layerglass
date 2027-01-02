//! Directories specified in the configuration include workspaces and extra skill, hook, and plugin
//! directories. Reads only regular directories under the home folder and explains why it skips the
//! rest.
use super::includes::Config;
use crate::model::declaration::{Reason, Scope, State};
use crate::sources::{Discovery, references::MAX_INCLUDES};
use std::path::{Path, PathBuf};

/// Hidden directories that declared paths may pass through. All are known configuration
/// directories.
const HIDDEN: &[&str] = &[".agents", ".claude", ".codex", ".config", ".openclaw"];

/// Resolves the path as written. Relative paths depend on where the Gateway starts, and environment
/// variable values are known only at startup.
pub(super) fn locate(scan: &Discovery<'_>, name: &str) -> Result<PathBuf, Reason> {
    if name.contains("${") {
        return Err(Reason::RuntimeRequired);
    }
    if name != "~" && !name.starts_with("~/") && !Path::new(name).is_absolute() {
        return Err(Reason::EntryPointRequired);
    }
    Ok(scan.roots.resolve(name, &scan.roots.home))
}

/// Checks whether the directory can be read. A directory that doesn't exist yet also qualifies.
/// `own` is this setup's state directory, whose name the user can choose.
pub(super) fn readable(
    scan: &mut Discovery<'_>,
    dir: &Path,
    own: Option<&Path>,
) -> Result<(), Reason> {
    let home = scan.roots.home.clone();
    let mut bases = vec![(Scope::Configured, home.as_path())];
    bases.extend(
        own.filter(|own| own.starts_with(&home))
            .map(|own| (Scope::Configured, own)),
    );
    match scan.declared_folder(dir, &bases, HIDDEN) {
        Ok(_) => Ok(()),
        Err(Reason::IncompleteSource) if crate::fs::paths::missing(dir) => Ok(()),
        Err(reason) => Err(reason),
    }
}

/// Expands each directory listed at `path`. Passes the index and path of each readable directory to
/// `collect`. Newly registered files record which configuration supplied them.
pub(super) fn each(
    scan: &mut Discovery<'_>,
    config: &Config,
    path: &[&str],
    state: &Path,
    mut collect: impl FnMut(&mut Discovery<'_>, usize, PathBuf),
) {
    let Some(list) = config.root.at(path) else {
        return;
    };

    for (n, (dir, place)) in list.texts().enumerate() {
        if n == MAX_INCLUDES {
            scan.incomplete_source(place.file);
            break;
        }
        let found = locate(scan, dir).and_then(|dir| {
            readable(scan, &dir, Some(state))?;
            Ok(dir)
        });
        match found {
            Ok(dir) => {
                let first = scan.catalog.files.len();
                collect(scan, n, dir);
                scan.declared_by(first, place.file);
            }
            Err(reason) => {
                scan.catalog.incomplete = true;
                let name = path[..if path[0] == "skills" {
                    path.len()
                } else {
                    path.len() - 1
                }]
                    .join(".");
                for fact in &mut scan.catalog.files[place.file].facts {
                    if fact.key == name && fact.state == State::Selected {
                        fact.set(State::Unconfirmed, reason, None);
                    }
                }
            }
        }
    }
}

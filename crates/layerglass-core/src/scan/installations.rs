//! Reads local installation evidence for the configuration picker. Never runs executables or infers
//! installation from the presence of a configuration directory.
use crate::model::{ToolClient, ToolInstallation};
use crate::sources::versions::version;
use crate::tools::{ClientPreference, ToolInfo};
use crate::{Roots, fs::disk, fs::paths, sources::npm_globals, sources::text, sources::versions};
use std::path::Path;

/// Checks the actual bundle path. A file with the same name or a damaged Info.plist isn't
/// trustworthy.
fn desktop(root: &Path, name: &str, bundle_id: Option<&str>) -> Option<Option<String>> {
    let package = root.join(format!("{name}.app/Contents"));
    let plist = text::bytes(&package.join("Info.plist")).ok()?.0;
    let value = plist::Value::from_reader(std::io::Cursor::new(plist)).ok()?;
    let dict = value.as_dictionary()?;
    if let Some(expected) = bundle_id
        && dict.get("CFBundleIdentifier")?.as_string()? != expected
    {
        return None;
    }
    let exec = dict.get("CFBundleExecutable")?.as_string()?;
    if Path::new(exec).file_name().and_then(|s| s.to_str()) != Some(exec) {
        return None;
    }
    paths::real_file(&package.join("MacOS").join(exec))?;
    Some(
        dict.get("CFBundleShortVersionString")
            .and_then(plist::Value::as_string)
            .and_then(version),
    )
}

/// Returns the command-line version recorded in the desktop app bundle's manifest.
fn bundled_version(manifest: &Path) -> Option<String> {
    let read = npm_globals::Manifest::read_file(manifest)?;
    read.version.as_deref().and_then(version)
}

/// Checks a standalone command's resolved file for an execute bit on Unix or an `.exe` extension on
/// other platforms. A matching name alone is insufficient on Unix.
pub(super) fn executable(path: &Path) -> bool {
    let Some(real) = paths::real_file(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        crate::fs::read_scope::open_regular(&real)
            .and_then(|file| file.metadata())
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    real.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

/// Collects installation targets first, then groups commands that link into bundles with their
/// respective targets. Doesn't read PATH.
fn probe(
    roots: &Roots,
    item: &ToolInfo,
    npm: &[std::path::PathBuf],
    paths: &mut super::agents::AgentPaths,
) -> Vec<ToolClient> {
    let mut targets = Vec::new();
    for root in [
        roots.home.join("Applications"),
        roots.system_path("Applications"),
    ] {
        for name in item.desktop {
            if let Some(v) = desktop(&root, name, item.bundle_id)
                && let Some(path) = paths::real_dir(&root.join(format!("{name}.app")))
            {
                targets.push((path, "macOS", v, true));
            }
        }
    }
    for prefix in ["opt/homebrew", "usr/local"] {
        for name in item.brew {
            for kind in ["Caskroom", "Cellar"] {
                let path = roots.system_path(prefix).join(kind).join(name);
                if let Some(v) = versions::newest(&path)
                    && let Some(real) = paths::real_dir(&path.join(&v))
                    && let Some(v) = version(&v)
                {
                    targets.push((real, "Homebrew", Some(v), item.desktop_brew.contains(name)));
                }
            }
        }
    }
    for &name in item.npm {
        for prefix in npm {
            let package = prefix.join(name);
            if let Some(manifest) = npm_globals::Manifest::read(&package)
                && manifest.name.is_none_or(|own| own == name)
                && let Some(v) = manifest.version.as_deref().and_then(version)
                && let Some(real) = paths::real_dir(&package)
            {
                targets.push((real, "npm", Some(v), false));
            }
        }
    }
    let command = item.command;
    let mut bins = vec![
        roots.home.join(".local/bin").join(command),
        roots.system_path("opt/homebrew/bin").join(command),
        roots.system_path("usr/local/bin").join(command),
    ];
    bins.extend(item.extra_bins.iter().map(|bin| roots.home.join(bin)));
    let mut links = std::collections::HashSet::new();
    for bin in bins {
        let Some(real) = paths::real_file(&bin) else {
            continue;
        };
        if let Some((package, _, _, _)) = targets
            .iter()
            .find(|(package, _, _, _)| real.starts_with(package))
        {
            links.insert(package.clone());
            continue;
        }
        let installed = versions::from_installer(roots, command, &bin);
        if let Some((entry, v)) = installed {
            targets.push((entry, "CLI", Some(v), false));
        } else if executable(&real) {
            targets.push((real, "CLI", None, false));
        }
    }
    // Versions from Claude's native launcher link and the standalone Codex CLI can be used to match
    // rules. Desktop build numbers can't substitute for them. Codex prefers a CLI with a known
    // version, then one with an unknown version, then a desktop bundle. Preserve discovery order
    // within each tier. `scan_for_clients` later replaces the default with the user's manual
    // selection if it's still valid in this scan.
    match item.client_preference {
        ClientPreference::DiscoveryOrder => {}
        ClientPreference::NativeVersion => {
            targets
                .sort_by_key(|(_, channel, version, _)| !(*channel == "CLI" && version.is_some()));
        }
        ClientPreference::CliVersion => {
            targets
                .sort_by_key(|(_, _, version, desktop)| (*desktop, !desktop && version.is_none()));
        }
    }
    let mut seen = std::collections::HashSet::new();
    targets
        .into_iter()
        .filter(|(path, _, _, _)| seen.insert(path.clone()))
        .map(|(path, channel, version, desktop)| ToolClient {
            desktop,
            id: paths.register_client(item.key, &path),
            channel: channel.into(),
            version,
            cli_version: item
                .desktop_cli
                .filter(|_| desktop)
                .and_then(|name| bundled_version(&path.join("Contents").join(name))),
            linked_command: links.contains(&path),
            location: roots.display(&path),
        })
        .collect()
}

/// Checks only tool-specific project entry points. Generic instruction and skill files can't
/// establish which tool a project uses.
pub(crate) fn inspect_project(roots: &Roots, dir: &Path, items: &mut [ToolInstallation]) {
    for (adapter, item) in crate::tools::registry().zip(items) {
        item.project_configuration = adapter.has_project_entry(roots, dir);
    }
}

/// Reuses directory metadata within a single probe. Never reuses results from an earlier probe. The
/// caller supplies the current mount table.
pub fn installations(roots: &Roots) -> Vec<ToolInstallation> {
    discover(roots, &mut Default::default())
}

/// Records the real path of each installation target. Launching never uses the abbreviated, masked
/// path shown to the user.
pub(super) fn discover(
    roots: &Roots,
    paths: &mut super::agents::AgentPaths,
) -> Vec<ToolInstallation> {
    let _cache = disk::Remembering::start();
    let npm = npm_globals::folders(roots);
    crate::tools::registry()
        .map(|adapter| {
            let item = adapter.info();
            let (custom, restricted_home) = adapter.custom_home(roots).parts();
            let root = custom.unwrap_or_else(|| roots.home.join(item.root));
            let (config, restricted_file) = item.config_env.map_or((None, false), |name| {
                crate::sources::named_path(roots, name).parts()
            });
            let config_file = config.is_some_and(|file| paths::real_file(&file).is_some());
            let status = paths::reference_dir(&root);
            let restricted = status
                .as_ref()
                .is_err_and(|(cause, _)| *cause != crate::model::ReferenceProblem::Missing);
            let clients = probe(roots, item, &npm, paths);
            let evidence = clients.first();
            ToolInstallation {
                name: item.name.to_owned(),
                installed: !clients.is_empty(),
                channel: evidence.map(|i| i.channel.clone()),
                version: evidence.and_then(|i| i.version.clone()),
                clients,
                has_configuration: status.is_ok() || config_file,
                project_configuration: false,
                restricted: restricted || restricted_home || restricted_file,
            }
        })
        .collect()
}

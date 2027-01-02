//! Registers content in source order and resolves plugins. Then checks rules, followed by skills,
//! agents and workflows together, then hooks and MCP servers. Each module handles its own checks.
use super::layers::{self, FOLDERS, Project, SHARED, Tier};
use super::plugins::{self, Switches};
use super::sources::Sources;
use super::standing::Standing;
use super::trust::Trust;
use super::{definitions, guidance, hooks, manifest, mcp, settings};
use crate::model::declaration::{Category, Scope};
use crate::sources::Discovery;
use std::collections::HashMap;
use std::path::Path;

/// Runs once per personal setup and once per project.
pub(super) fn collect(scan: &mut Discovery<'_>) {
    let home = scan.roots.home.clone();
    let own = scan
        .home
        .map_or_else(|| home.join(super::ROOT), Path::to_path_buf);
    let project = scan
        .project
        .map(|current| Project::new(scan.roots, current));
    let mut sources = Sources::default();

    scan.layer(Scope::Personal, own);
    let preferences = settings::apply(scan);
    settings::shortcuts(scan);
    sources.skills(scan, "skills", Tier::CliOnly);
    let trust = preferences.map(|doc| Trust::new(scan, doc.as_ref()));
    scan.layer(Scope::Personal, home.join(".gemini"));
    sources.skills(scan, "skills", Tier::CliOnly);
    sources.standalone(scan, Tier::Global);

    let shared = home.join(SHARED);
    scan.layer(Scope::Personal, shared.clone());
    let switches = Switches::read(scan);
    sources.folder(scan, Tier::Global, &[shared]);
    scan.layer(Scope::Compatibility, home.join(".agents"));
    sources.skills(scan, "skills", Tier::Common);
    if let Some(project) = &project {
        folders(scan, &mut sources, project);
    }

    // Manifests can point to files inside plugins. Register all plugins before expanding the
    // remaining manifests to avoid registering the same file twice.
    manifest::expand(scan, &mut sources, project.as_ref(), |kind| {
        kind == Category::Plugins
    });
    let mut standing = Standing {
        trusted: trust.map(|list| project.as_ref().is_none_or(|project| list.covers(project))),
        plugins: HashMap::new(),
    };
    let installed = plugins::apply(scan, &mut sources, &mut standing, &switches);
    manifest::expand(scan, &mut sources, project.as_ref(), |kind| {
        kind != Category::Plugins
    });
    plugins::listed(scan, &mut sources, &standing, project.as_ref(), installed);
    guidance::apply(scan, &sources, &standing);
    definitions::apply(scan, &sources, &standing);
    hooks::apply(scan, &sources, &standing);
    mcp::apply(scan, &sources, &standing);
}

/// Registers each level of the project directory tree and the repository's directory for the
/// current user.
fn folders(scan: &mut Discovery<'_>, sources: &mut Sources, project: &Project) {
    let personal = layers::personal(scan, project);
    for dir in &project.chain {
        let scope = project.scope(dir);
        scan.layer(scope, dir.clone());
        sources.standalone(scan, Tier::Workspace);
        if personal.as_ref() == Some(dir) {
            continue;
        }
        // Resolve relative paths in the manifest first from the directory containing `.agents`,
        // then from the repository root.
        let bases = [dir.clone(), project.root.clone()];
        for name in FOLDERS {
            scan.layer(scope, dir.join(name));
            sources.folder(scan, Tier::Workspace, &bases);
        }
    }
    if let Some(dir) = personal {
        // If the personal directory is also a level in the project tree, register it once. Give it
        // the higher precedence of a personal directory and try both bases for relative paths.
        let bases = match project.chain.contains(&dir) {
            true => vec![dir.clone(), project.root.clone()],
            false => vec![project.root.clone()],
        };
        for name in FOLDERS {
            scan.layer(project.scope(&dir), dir.join(name));
            sources.folder(scan, Tier::Personal, &bases);
        }
    }
}

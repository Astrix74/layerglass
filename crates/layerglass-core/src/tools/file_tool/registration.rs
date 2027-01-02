//! Collects configuration sources according to tool rules, checks project access and registers
//! watch locations and permission to read files by ID.

use super::FileRules;
use crate::{
    PreviewDirectory,
    fs::paths,
    model::{ToolClient, declaration::Scope},
    reading::Builder,
    sources::{
        Client, Inventory, SourceFile,
        resource::{ReadPolicy, Source as Resource},
    },
};
use std::path::Path;

/// Registers sources according to the tool's rules. For temporary previews, checks access both
/// before and after registration.
pub(super) fn inventory(
    rules: &dyn FileRules,
    b: &mut Builder,
    project: Option<(&Path, Option<&crate::tools::ProjectRecord>)>,
    home: &Path,
    installed: Option<&ToolClient>,
    preview: Option<&PreviewDirectory>,
) -> Option<Inventory> {
    if preview.is_some_and(|dir| !dir.is_current()) {
        return None;
    }
    let client = installed.map(|client| Client {
        desktop: client.desktop,
        version: client.version.as_deref(),
    });
    let catalog = Inventory::collect(
        b.roots(),
        project.map(|(dir, _)| dir),
        Some(home),
        client,
        &|kind, path| rules.format(kind, path),
        &mut b.observed,
        |scan| rules.collect(scan, project.and_then(|(_, record)| record)),
    );
    preview
        .is_none_or(PreviewDirectory::is_current)
        .then_some(catalog)
}

/// The repository root and ancestor directories also count as project sources.
pub(super) fn in_project(file: &SourceFile) -> bool {
    matches!(file.scope, Scope::Project | Scope::Parent)
}

/// Watches entry points, directories and links traversed for these sources. For an entry point
/// denied read access, watches only its name and never subscribes to content outside the allowed
/// scope.
fn watch_sources(b: &mut Builder, catalog: &Inventory) {
    for path in &catalog.watched {
        b.watch_named_file(path.clone());
    }
    for path in &catalog.awaited {
        b.watch_entry(path);
    }
    // Add intermediate links and resolved targets only for authorized entry points.
    for reg in catalog.registry.iter().flatten() {
        if reg.path != reg.stamp.real {
            b.watch_links(&reg.path);
        }
    }
    for tree in &catalog.trees {
        if paths::real_dir(tree).is_some_and(|p| p == *tree && !b.roots().home.starts_with(&p)) {
            b.watch_tree(tree.clone());
        }
        b.watch_entry(tree);
    }
    for dir in &catalog.markdown_dirs {
        if paths::real_dir(dir)
            .is_some_and(|real| real == *dir && !b.roots().home.starts_with(&real))
        {
            b.watch_names(dir.clone(), &["*.md"]);
        }
    }
}

/// Assigns file IDs in source order for later item references. Permission to read project files is
/// tied to the current authorization.
pub(super) fn register_sources(
    b: &mut Builder,
    catalog: &mut Inventory,
    setup: &str,
    generation: u64,
) -> Vec<String> {
    // A file may be replaced twice between registration and the actual subscription. The adapter
    // watches only the original directories and their entries in the parent directories.
    b.watch_pinned(|b| watch_sources(b, catalog));
    let mut files = Vec::new();
    for (n, path) in catalog.paths.iter().enumerate() {
        let grant = if in_project(&catalog.files[n]) {
            generation
        } else {
            0
        };
        let policy = ReadPolicy::Registered(
            if catalog.registry[n].is_some() {
                format!("{setup}:{grant}")
            } else {
                format!("denied:{setup}:{grant}")
            },
            catalog.registry[n].clone().map(Box::new),
        );
        let id = b.source(
            Resource::Disk {
                path: path.clone(),
                policy,
            },
            catalog.reads.remove(&n),
            false,
        );
        files.push(id);
    }
    files
}

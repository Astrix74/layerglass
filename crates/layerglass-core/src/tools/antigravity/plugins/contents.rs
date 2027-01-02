//! Registers skills, agents, rules, hooks, and MCP servers from a plugin's standard locations, plus
//! manifests in its root directory that list additional content. See
//! <https://antigravity.google/docs/build-plugins/>.
use super::super::hooks::PORTABLE;
use super::super::layers::Tier;
use super::super::sources::{Manifest, PLUGIN, Shared, Sources, manifest_rank};
use super::skills;
use crate::model::declaration::Category;
use crate::sources::Discovery;
use serde_json::Value;
use std::path::PathBuf;

/// Manifests allowed in a plugin's root directory.
const LISTS: [(&str, Category); 3] = [
    ("skills.json", Category::Skills),
    ("rules.json", Category::Rules),
    ("agents.json", Category::Agents),
];

/// The plugin directory. The manifest may be in a dedicated subdirectory.
pub(super) fn root(scan: &Discovery<'_>, file: usize) -> Option<PathBuf> {
    let path = &scan.catalog.paths[file];
    let name = PLUGIN.get(manifest_rank(path))?;
    path.ancestors()
        .nth(name.split('/').count())
        .map(PathBuf::from)
}

/// Registers content from standard plugin locations and returns the root manifests still to expand.
/// For portable plugins, checks the specification version first and returns the file declaring an
/// incompatible version.
pub(super) fn contents(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    folder: &std::path::Path,
    tier: Tier,
    manifest: usize,
    data: &Value,
) -> Result<Vec<Manifest>, usize> {
    let scope = scan.catalog.files[manifest].scope;
    let first = scan.catalog.files.len();
    scan.layer(scope, folder.to_path_buf());
    let portable = data.get("$schema").and_then(Value::as_str).and_then(|url| {
        let (host, path) = url.trim().split_once("://")?.1.split_once('/')?;
        host.eq_ignore_ascii_case(PORTABLE).then_some(path)
    });
    let files = |scan: &mut Discovery<'_>, name| {
        (
            scan.register_file_index("hooks.json", Category::Hooks),
            scan.register_file_index(name, Category::Mcp),
        )
    };
    // All files in a portable plugin must use the specification version declared in its manifest.
    // An unsupported version invalidates the entire plugin. See
    // <https://antigravity.google/docs/build-plugins/#specification-schema-urls>.
    let checked = if let Some(path) = portable {
        let version = match path {
            "schemas/1.0.0/plugin.schema.json" => "1.0.0",
            "schemas/1.1.0/plugin.schema.json" => "1.1.0",
            _ => return Err(manifest),
        };
        let (hooks, mcp) = files(scan, "mcp.json");
        for (child, kind) in [(mcp, "mcp"), (hooks, "hooks")] {
            let Some(file) = child else { continue };
            let Some(doc) = scan.json(file) else { continue };
            let expected = format!("https://{PORTABLE}/schemas/{version}/{kind}.schema.json");
            if kind == "hooks" && version == "1.0.0"
                || doc.data.get("$schema").and_then(Value::as_str) != Some(expected.as_str())
            {
                scan.declared_by(first, manifest);
                return Err(file);
            }
        }
        Some((hooks, mcp))
    } else {
        None
    };
    // For matching names, the first registered source wins. Skills named in `plugin.json` come
    // first, then root manifests, then the default directory.
    let named = data.get("skills").filter(|_| portable.is_none());
    skills::named(scan, sources, tier, named);
    let mut lists = Vec::new();
    for (name, kind) in LISTS {
        if let Some(file) = scan.register_file_index(name, kind) {
            lists.push(Manifest {
                file,
                kind,
                tier,
                bases: vec![folder.to_path_buf()],
                source: sources.source(),
                inherited_by: None,
            });
        }
    }
    sources.plugin_skills(scan, skills::FOLDER, tier, true);
    sources.agents(scan, "agents", tier);
    sources.flat(scan, "rules", Category::Rules, tier);
    let (hooks, mcp) = checked.unwrap_or_else(|| files(scan, "mcp_config.json"));
    if let Some(file) = hooks {
        sources.hooks.push(Shared::new(file, tier));
    }
    if let Some(file) = mcp {
        let overlay = if portable.is_some() {
            scan.register_file_index("com.google.antigravity/mcp_config.json", Category::Mcp)
        } else {
            None
        };
        sources.servers.push((Shared::new(file, tier), overlay));
    }
    scan.declared_by(first, manifest);
    for child in &mut scan.catalog.files[first..] {
        child.plugin_root = Some(folder.to_path_buf());
    }
    Ok(lists)
}

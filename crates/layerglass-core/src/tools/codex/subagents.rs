//! Codex reads role declarations and recursively discovered role files by configuration layer.
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/agent-roles/src/loader.rs>
use crate::fs::paths;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::model::ids;
use crate::model::{AgentSkip, Detail, Group, Item, Kind, KindId, Source, Subagent};
use crate::reading::Builder;

/// Settings inherited from the session that starts the subagent. Values set in the subagent have no
/// effect.
const IGNORED: [&str; 5] = [
    "sandbox_mode",
    "approval_policy",
    "model_provider",
    "mcp_servers",
    "service_tier",
];

/// Excludes these fields from the remaining field list. The row and the first few lines of the
/// detail view already show them, and the file contains the body.
const NOT_FIELDS: [&str; 3] = ["name", "description", "developer_instructions"];

/// Valid definitions in higher layers replace roles with the same name. Projects supply only
/// trusted configuration directories.
pub(super) fn kind(home: &Path, projects: impl Iterator<Item = PathBuf>, b: &mut Builder) -> Kind {
    let mut kind = Kind {
        id: KindId::CodexSubagents,
        files: Vec::new(),
        items: Vec::new(),
        unread: Vec::new(),
    };
    let system = b.roots().system_path(super::SYSTEM_FOLDER);
    let mut winners = BTreeMap::<String, (Option<usize>, String)>::new();
    for (folder, source) in [(system, Source::Managed), (home.to_owned(), Source::User)]
        .into_iter()
        .chain(projects.map(|folder| (folder, Source::Project)))
    {
        let mut seen = BTreeSet::new();
        for role in definitions(&folder, b) {
            let Some(path) = role.path else {
                if let (Some(name), Some(description)) = (role.name, role.description)
                    && !description.trim().is_empty()
                    && seen.insert(name.clone())
                {
                    let previous = winners.get(&name).and_then(|(index, _)| *index);
                    winners.insert(name, (previous, description));
                }
                continue;
            };
            let file = b.file(&path);
            kind.unread.extend(b.is_broken(&file).then(|| file.clone()));
            let Some(opened) = b.open(&file) else {
                continue;
            };
            let Some(read) = opened.json() else { continue };
            let node = read.node;
            let text = |key| {
                read.text(node.get(key))
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            };
            let declared = role.name.is_some();
            let name = text("name").or(role.name);
            let lower = name.as_ref().and_then(|name| winners.get(name));
            let description = if node.get("description").is_some() {
                text("description")
            } else {
                role.description
                    .or_else(|| lower.map(|(_, desc)| desc.clone()))
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            };
            let instructions = text("developer_instructions").is_some()
                || declared && node.get("developer_instructions").is_none();
            let missing: Vec<_> = NOT_FIELDS
                .into_iter()
                .zip([name.is_none(), description.is_none(), !instructions])
                .filter(|(_, absent)| *absent)
                .map(|(key, _)| key.to_owned())
                .collect();
            let at =
                missing
                    .iter()
                    .find_map(|key| node.get(key))
                    .map(|value| crate::model::Written {
                        file: file.clone(),
                        lines: read.lines_of_node(value),
                    });
            let diagnostic =
                crate::model::DefinitionDiagnostic::required(file.clone(), missing, at);

            let skip = match (&name, &description, instructions) {
                (None, ..) => Some(AgentSkip::NoRequiredName),
                (_, None, _) => Some(AgentSkip::NoDescription),
                (_, _, false) => Some(AgentSkip::NoInstructions),
                (Some(key), Some(_), true) if !seen.insert(key.clone()) => {
                    Some(AgentSkip::Overridden)
                }
                (Some(key), Some(desc), true) => {
                    if let Some((Some(index), _)) = lower
                        && let Detail::Subagent(a) = &mut kind.items[*index].detail
                    {
                        a.skip = Some(AgentSkip::Overridden);
                    }
                    winners.insert(key.clone(), (Some(kind.items.len()), desc.clone()));
                    None
                }
            };
            // Preserve the written values even for fields inherited from the main session. Show why
            // each value has no effect alongside its field.
            let mut fields = read.fields(node, &NOT_FIELDS);
            for field in &mut fields {
                if IGNORED.contains(&field.name.as_str()) {
                    field.ignored = Some(crate::model::FieldOff::MainSession);
                }
            }
            kind.items.push(Item {
                id: if declared {
                    ids::id('i', &["codexSubagent", &Builder::key(&path), &role.key])
                } else {
                    ids::id('i', &["codexSubagent", &Builder::key(&path)])
                },
                group: Group::Plain,
                source,
                plugin: None,
                // If `name` is missing, use the filename without `.toml`.
                name: name.unwrap_or_else(|| {
                    path.file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                }),
                file: file.clone(),
                lines: None,
                detail: Detail::Subagent(Subagent {
                    diagnostic,
                    description,
                    scoped_name: None,
                    fields,
                    uses: Vec::new(),
                    skip,
                }),
            });
        }
    }
    kind
}

/// A declaration can supply a name and description for a file. Automatically discovered files lack
/// both hints.
struct Role {
    path: Option<PathBuf>,
    name: Option<String>,
    description: Option<String>,
    key: String,
}

/// Within a layer, reads declarations by role key first, then unreferenced files by path.
fn definitions(folder: &Path, b: &mut Builder) -> Vec<Role> {
    let mut roles = Vec::new();
    let mut declared = BTreeSet::new();
    let config = folder.join("config.toml");
    if paths::real_file(&config).is_some() {
        let file = b.file(&config);
        if let Some(opened) = b.open(&file)
            && let Some(read) = opened.json()
            && let Some(fields) = read.node.get("agents").and_then(|node| node.members())
        {
            for field in fields {
                let path = field
                    .value
                    .get("config_file")
                    .and_then(|n| n.as_str())
                    .map(|name| b.roots().resolve(name, folder));
                if let Some(path) = &path {
                    declared.insert(paths::follow(path).unwrap_or_else(|| path.clone()));
                }
                let name = read.mask.name(field);
                roles.push(Role {
                    path,
                    name: Some(name.clone()),
                    description: read.text(field.value.get("description")),
                    key: name,
                });
            }
        }
    }
    roles.sort_by(|a, b| a.key.cmp(&b.key));
    let mut files = b.files_below_with_hidden(&folder.join("agents"), "toml");
    files.sort();
    for path in files {
        if !declared.contains(&paths::follow(&path).unwrap_or_else(|| path.clone())) {
            roles.push(Role {
                path: Some(path),
                name: None,
                description: None,
                key: String::new(),
            });
        }
    }
    roles
}

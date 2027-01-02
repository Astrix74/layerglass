//! Checks the entire manifest and every declared path in a trusted administrator plugin before
//! applying plugin policy.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPlugins.ts#L272-L331>
use super::super::{
    mcp::connection::{connects, is_local},
    schema::{HOOK, TEXTS, object},
};
use super::{Plugin, manifest, prompt::LIMIT};
use crate::{
    format::shape::{Shape, field, fits, required},
    fs::{paths, read_scope},
};
use serde_json::Value;
use std::path::Path;

/// Administrator manifests require correct field types. Path lists and servers also require
/// individual checks.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manifest.ts#L25-L46>
const MANIFEST: Shape = object(&[
    field("version", Shape::Text),
    field("description", Shape::Text),
    field("keywords", TEXTS),
    field("homepage", Shape::Text),
    field("license", Shape::Text),
    field(
        "author",
        Shape::OneOf(&[
            Shape::Text,
            object(&[field("name", Shape::Text), field("email", Shape::Text)]),
        ]),
    ),
    field("rootSkillFallback", Shape::Switch),
    field("sessionStart", object(&[required("skill", Shape::Filled)])),
    field("interface", object(&[field("locales", Shape::Text)])),
    field("hooks", Shape::List(&HOOK, 0)),
    field("skillInstructions", Shape::Text),
    field("systemPrompt", Shape::Text),
    field("systemPromptPath", Shape::Text),
]);

/// Returns the field that prevents loading. Possible causes include a duplicate plugin ID or a path
/// outside the plugin.
pub(super) fn mistake<'a>(
    plugin: &Plugin,
    previous: &[Plugin],
    data: &'a Value,
) -> Option<&'a str> {
    if manifest::name(data).is_none() || previous.iter().any(|p| p.managed && p.id == plugin.id) {
        return Some("name");
    }
    let mut bad = Vec::new();
    if !fits(data, &MANIFEST, &mut bad) {
        return data
            .as_object()?
            .get_key_value(bad.first()?)
            .map(|(name, _)| name.as_str());
    }
    if data
        .pointer("/sessionStart/skill")
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().is_empty())
    {
        return Some("sessionStart");
    }
    let folder = &plugin.folder;
    for field in ["skills", "agents", "commands"] {
        let Some(paths) = manifest::listed(data, field, folder) else {
            return Some(field);
        };
        for path in paths {
            let Some(path) = path else {
                return Some(field);
            };
            let path = folder.join(path);
            if paths::real_dir(&path).is_none()
                && !(field == "commands"
                    && path.extension().is_some_and(|e| e == "md")
                    && paths::real_file(&path).is_some())
            {
                return Some(field);
            }
        }
    }
    let inside = |text: &str| manifest::inside(text, folder).map(|p| folder.join(p));
    let dir = |text: &str| inside(text).and_then(|p| paths::real_dir(&p)).is_some();
    if data
        .pointer("/interface/locales")
        .and_then(Value::as_str)
        .is_some_and(|s| !dir(s))
    {
        return Some("interface");
    }
    if let Some(servers) = data.get("mcpServers")
        && servers.as_object().is_none_or(|map| {
            map.iter()
                .any(|(name, node)| name.trim().is_empty() || !server(folder, node))
        })
    {
        return Some("mcpServers");
    }
    if data["systemPrompt"]
        .as_str()
        .is_some_and(|s| s.trim().len() > LIMIT)
    {
        return Some("systemPrompt");
    }
    if let Some(text) = data["systemPromptPath"].as_str()
        && inside(text.trim())
            .and_then(|p| paths::real_file(&p))
            .is_none_or(|path| {
                read_scope::metadata(&path).is_ok_and(|stat| stat.st_size > LIMIT as i64)
            })
    {
        return Some("systemPromptPath");
    }
    None
}

/// Local programs can come from `PATH` or a file inside the plugin. A specified working directory
/// must be an existing subdirectory.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPlugins.ts#L148-L176>
fn server(folder: &Path, node: &Value) -> bool {
    if !connects(node) {
        return false;
    }
    if is_local(node) != Some(true) {
        return true;
    }
    let local = |text: &str| manifest::inside(text, folder).map(|p| folder.join(p));
    let command = node["command"].as_str().unwrap_or_default();
    let plain = !command.contains(['/', '\\']) && !Path::new(command).is_absolute();
    (plain || local(command).and_then(|p| paths::real_file(&p)).is_some())
        && node["cwd"]
            .as_str()
            .is_none_or(|s| local(s).and_then(|p| paths::real_dir(&p)).is_some())
}

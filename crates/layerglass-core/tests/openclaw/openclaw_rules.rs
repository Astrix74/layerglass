//! Tests how OpenClaw 2026.12 merges configuration and accepts or rejects it as a whole. Also
//! covers agents, workspaces, skills, hooks, plugins, and MCP. See `src/tools/openclaw/` for links
//! to the official source code.

/// The built-in agent's own settings.
#[path = "openclaw_rules/agent_settings.rs"]
mod agent_settings;
/// Merging and validation of the main configuration and its separate files.
#[path = "openclaw_rules/config.rs"]
mod config;
/// Hooks and plugins.
#[path = "openclaw_rules/extensions.rs"]
mod extensions;
/// Plugin formats, contents, and handling of duplicate names.
#[path = "openclaw_rules/plugins.rs"]
mod plugins;
/// Settings, providers, and MCP servers shown in the list.
#[path = "openclaw_rules/settings.rs"]
mod settings;
/// Skill sources and handling of duplicate names.
#[path = "openclaw_rules/skills.rs"]
mod skills;
/// The official schema and cross-field validation.
#[path = "openclaw_rules/validation.rs"]
mod validation;
/// Agents, workspaces, and bootstrap files.
#[path = "openclaw_rules/workspaces.rs"]
mod workspaces;

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::Declaration;

/// The main configuration.
const CONFIG: &str = "~/.openclaw/openclaw.json";

/// The current file's declaration takes effect with no other source involved.
const HERE: (&str, &str, Option<&str>) = ("Selected", "Declared here", None);

fn with_config(f: &Fixture, text: &str) -> Reported {
    f.home(".openclaw/openclaw.json", text);
    read(f, "OpenClaw", None)
}

fn install(f: &Fixture, version: &str) {
    f.home(
        ".npm-global/lib/node_modules/openclaw/package.json",
        &format!(r#"{{"name":"openclaw","version":"{version}"}}"#),
    );
}

fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    let file = c
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no entry for {path}"));
    let item = c.entries(file).find(|item| item.name == name);
    declaration(item.unwrap_or_else(|| {
        let names: Vec<_> = c.entries(file).map(|item| &item.name).collect();
        panic!("no {name} in {path}, only {names:?}")
    }))
}

fn result<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    c.result(fact(c, path, name))
}

fn state(c: &Reported, path: &str, name: &str) -> String {
    let found = result(c, path, name);
    format!("{} / {}", found.0, found.1)
}

fn line(c: &Reported, path: &str, name: &str) -> Option<u32> {
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    let item = c.entries(file).find(|item| item.name == name).unwrap();
    item.lines.as_ref().map(|lines| lines.from)
}

fn paths(c: &Reported) -> Vec<&str> {
    c.files.iter().map(|file| file.path.as_str()).collect()
}

/// A skill with only the required fields.
fn named(name: &str) -> String {
    format!("---\nname: {name}\ndescription: example\n---\nbody")
}

fn setting<'a>(c: &'a Reported, path: &str, name: &str) -> &'a layerglass_core::model::Value {
    let Some(layerglass_core::model::declaration::Content::Setting(value)) =
        &fact(c, path, name).content
    else {
        panic!("{path} {name}")
    };
    &value.value
}

//! Tests what Kimi Code 2.11 reads, trust requirements, switches, and duplicate names. See
//! `src/tools/kimi/` for links to the official source code.

/// `config.toml`, `local.toml`, and hooks.
#[path = "kimi_rules/config.rs"]
mod config;
/// Skills and agents.
#[path = "kimi_rules/extensions.rs"]
mod extensions;
/// Instructions and system prompts.
#[path = "kimi_rules/instructions.rs"]
mod instructions;
/// Managed configuration and restrictions.
#[path = "kimi_rules/managed.rs"]
mod managed;
/// MCP servers and project trust.
#[path = "kimi_rules/mcp.rs"]
mod mcp;
/// Installed plugins and their contents.
#[path = "kimi_rules/plugins.rs"]
mod plugins;

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::declaration::{Reason, State};
use layerglass_core::{PreviewDirectory, model::Declaration};

/// The personal configuration file.
const CONFIG: &str = "~/.kimi-code/config.toml";

/// Plugin installation records.
const INSTALLED: &str = "~/.kimi-code/plugins/installed.json";

/// The current file's declaration takes effect with no other source involved.
const HERE: (&str, &str, Option<&str>) = ("Selected", "Declared here", None);
/// The declaration is invalid.
const WRONG: (&str, &str, Option<&str>) = ("Invalid", "Invalid declaration", None);
/// An item loaded alongside this one is invalid.
const BESIDE_WRONG: (&str, &str, Option<&str>) = ("Disabled", "Invalid sibling", None);

fn personal(f: &Fixture) -> Reported {
    read(f, "Kimi Code", None)
}

/// Opens `repo` as the current project.
fn project(f: &Fixture) -> Reported {
    project_at(f, "repo")
}

fn project_at(f: &Fixture, dir: &str) -> Reported {
    let grant = PreviewDirectory::open(&f.path(dir), &f.roots).unwrap();
    read(f, "Kimi Code", Some(&grant))
}

/// Writes a trust record.
fn trust(f: &Fixture, dir: &str) {
    let record = serde_json::json!({ "root": f.path(dir), "trustedAt": "2026-12-01T00:00:00Z" });
    let name = dir.replace('/', "_");
    f.home(
        &format!(".kimi-code/workspace-trust/wd_{name}_0123456789ab"),
        &record.to_string(),
    );
}

/// Writes installation records with each plugin's ID and enabled state.
fn installed(f: &Fixture, plugins: &[(&str, bool)]) {
    let records: Vec<_> = plugins
        .iter()
        .map(|(id, enabled)| {
            let root = f.path(&format!(".kimi-code/plugins/managed/{id}"));
            serde_json::json!({ "id": id, "root": root, "enabled": enabled })
        })
        .collect();
    let text = serde_json::json!({ "version": 1, "plugins": records });
    f.home(".kimi-code/plugins/installed.json", &text.to_string());
}

/// Writes a plugin manifest.
fn plugin(f: &Fixture, id: &str, text: &str) {
    f.home(
        &format!(".kimi-code/plugins/managed/{id}/kimi.plugin.json"),
        text,
    );
}

/// The path to a plugin manifest as shown in the report.
fn manifest(id: &str) -> String {
    inside(id, "kimi.plugin.json")
}

/// The path to a file inside a plugin as shown in the report.
fn inside(id: &str, name: &str) -> String {
    format!("~/.kimi-code/plugins/managed/{id}/{name}")
}

fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    let file = c
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| {
            let paths: Vec<_> = c.files.iter().map(|file| &file.path).collect();
            panic!("no entry for {path}, only {paths:?}")
        });
    let item = c.entries(file).find(|item| item.name == name);
    declaration(item.unwrap_or_else(|| {
        let names: Vec<_> = c.entries(file).map(|item| &item.name).collect();
        panic!("no {name} in {path}, only {names:?}")
    }))
}

fn result<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    c.result(fact(c, path, name))
}

/// The line where an item appears.
fn line(c: &Reported, path: &str, name: &str) -> Option<u32> {
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    let item = c.entries(file).find(|item| item.name == name).unwrap();
    item.lines.as_ref().map(|lines| lines.from)
}

/// Whether this file is registered.
fn registered(c: &Reported, path: &str) -> bool {
    c.files.iter().any(|file| file.path == path)
}

/// A skill or agent with only the required fields.
fn named(name: &str) -> String {
    format!("---\nname: {name}\ndescription: example\n---\nbody")
}

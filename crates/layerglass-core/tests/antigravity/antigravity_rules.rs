//! Tests source order, manifests, rules, plugins, hooks, MCP, and personal settings in Antigravity
//! CLI 1.6. See `src/tools/antigravity/` and `docs/tools/antigravity.md` for documentation and CLI
//! checks.

/// Source order, repository boundaries, and trust for skills and agents.
#[path = "antigravity_rules/layers.rs"]
mod layers;
/// What manifests include and exclude.
#[path = "antigravity_rules/manifests.rs"]
mod manifests;
/// Plugin skill locations and the manifest at the plugin root.
#[path = "antigravity_rules/plugin_lists.rs"]
mod plugin_lists;
/// Multiple plugins or sources that point to the same content.
#[path = "antigravity_rules/plugin_sources.rs"]
mod plugin_sources;
/// Plugin switches and plugin contents.
#[path = "antigravity_rules/plugins.rs"]
mod plugins;
/// How rule files load.
#[path = "antigravity_rules/rules.rs"]
mod rules;
/// Personal settings, keyboard shortcuts, hooks, and MCP servers.
#[path = "antigravity_rules/settings.rs"]
mod settings;
/// Ownership, notices, and IDs when plugins share a manifest or file.
#[path = "antigravity_rules/shared_sources.rs"]
mod shared_sources;

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::{PreviewDirectory, model::Declaration};

/// Personal settings.
const SETTINGS: &str = ".gemini/antigravity-cli/settings.json";

/// The directory for personal plugins.
const PLUGINS: &str = ".gemini/config/plugins";

/// The current file's declaration takes effect with no other source involved.
const HERE: (&str, &str, Option<&str>) = ("Selected", "Declared here", None);

fn personal(f: &Fixture) -> Reported {
    read(f, "Antigravity CLI", None)
}

/// Opens the specified directory as the current project with trust already granted.
fn trusted(f: &Fixture, dir: &str) -> Reported {
    f.home(SETTINGS, r#"{"trustedWorkspaces":["~/repo"]}"#);
    opened(f, dir)
}

fn opened(f: &Fixture, dir: &str) -> Reported {
    let grant = PreviewDirectory::open(&f.path(dir), &f.roots).unwrap();
    read(f, "Antigravity CLI", Some(&grant))
}

fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    let file = c
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no entry for {path}, only {:?}", paths(c)));
    let item = c.entries(file).find(|item| item.name == name);
    declaration(item.unwrap_or_else(|| {
        let names: Vec<_> = c.entries(file).map(|item| &item.name).collect();
        panic!("no {name} in {path}, only {names:?}")
    }))
}

fn result<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    c.result(fact(c, path, name))
}

fn state<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str) {
    let fact = fact(c, path, name);
    (fact.state.key(), fact.reason.key())
}

fn paths(c: &Reported) -> Vec<&str> {
    c.files.iter().map(|file| file.path.as_str()).collect()
}

/// Writes a plugin's manifest and other files at paths relative to its directory.
fn put_plugin(f: &Fixture, name: &str, extra: &str, files: &[(&str, &str)]) {
    f.home(
        &format!("{PLUGINS}/{name}/plugin.json"),
        &format!(r#"{{"name":"{name}"{extra}}}"#),
    );
    for (place, text) in files {
        f.home(&format!("{PLUGINS}/{name}/{place}"), text);
    }
}

fn in_plugins(place: &str) -> String {
    format!("~/{PLUGINS}/{place}")
}

/// A skill or agent with only the required fields.
fn named(name: &str) -> String {
    format!("---\nname: {name}\ndescription: example\n---\nbody")
}

#[test]
fn antigravity_registers_settings_fields_and_native_events() {
    use layerglass_core::{
        field_sentence, hook_events,
        model::{ConfigDomain, FieldOwner, ToolId},
        setting_sentence, setting_topics,
    };
    let tool = ToolId::try_from("antigravityCli".to_owned()).unwrap();
    assert_eq!(
        setting_topics(tool)
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        [
            "models",
            "permissions",
            "agents",
            "appearance",
            "input",
            "voice",
            "notifications"
        ]
    );
    for key in [
        "customModelsConfig.customModels.<name>",
        "title.command",
        "live.volume",
        "showHeadlessSessions",
    ] {
        let text = setting_sentence(tool, ConfigDomain::Config, key).unwrap();
        assert!(!text.en.is_empty() && !text.zh.is_empty());
    }
    for (owner, field) in [
        (FieldOwner::Skill, "disable-slash-command"),
        (FieldOwner::Subagent, "inheritCustomizations"),
        (FieldOwner::Hook, "enabled"),
        (FieldOwner::Plugin, "skills"),
        (FieldOwner::McpServer, "timeoutSeconds"),
    ] {
        let text = field_sentence(tool, owner, field).unwrap();
        assert!(!text.en.is_empty() && !text.zh.is_empty());
    }
    let events = hook_events(tool);
    assert_eq!(
        events
            .iter()
            .map(|event| event.name.as_str())
            .collect::<Vec<_>>(),
        [
            "SessionStart",
            "PreToolUse",
            "PostToolUse",
            "PreInvocation",
            "PostInvocation",
            "Stop"
        ]
    );
    assert!(events.iter().all(|event| event.sentence.is_some()));
}

#[path = "antigravity_rules/preferences.rs"]
mod preferences;

//! Tests what ZCode 4.2 reads, its switches, duplicate names, and differences between the two
//! clients. See `src/tools/zcode/` for links to the official source code.

/// Configuration file selection, settings, and hooks.
#[path = "zcode_rules/config.rs"]
mod config;
/// Skills, commands, and subagents.
#[path = "zcode_rules/extensions.rs"]
mod extensions;
/// Instructions and project directories.
#[path = "zcode_rules/instructions.rs"]
mod instructions;
/// MCP servers.
#[path = "zcode_rules/mcp.rs"]
mod mcp;
/// Plugin sources, switches, and contents.
#[path = "zcode_rules/plugins.rs"]
mod plugins;

use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::model::declaration::{Content, Reason, SettingContent, State};
use layerglass_core::{PreviewDirectory, model::Declaration};

/// A set of runnable hooks.
const HOOK: &str = r#"[{"hooks":[{"type":"command","command":"true"}]}]"#;

/// The personal configuration file.
const CONFIG: &str = "~/.zcode/cli/config.json";
/// The current project's configuration file.
const PROJECT: &str = "~/repo/.zcode/config.json";

fn personal(f: &Fixture) -> Reported {
    read(f, "ZCode", None)
}

/// Opens `repo` as the current project.
fn project(f: &Fixture) -> Reported {
    project_at(f, "repo")
}

fn project_at(f: &Fixture, dir: &str) -> Reported {
    let grant = PreviewDirectory::open(&f.path(dir), &f.roots).unwrap();
    read(f, "ZCode", Some(&grant))
}

fn install_cli(f: &Fixture) {
    f.system("opt/homebrew/Cellar/zcode/4.2.0/receipt", "");
}

fn install_desktop(f: &Fixture) {
    f.system(
        "Applications/ZCode.app/Contents/Info.plist",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>example.zcode</string>
<key>CFBundleExecutable</key><string>client</string>
<key>CFBundleShortVersionString</key><string>4.2.1</string>
</dict></plist>"#,
    );
    f.system("Applications/ZCode.app/Contents/MacOS/client", "fixture");
}

/// Sets up the client for each case. An absent value means there's no evidence of installation.
fn install(f: &Fixture, desktop: Option<bool>) {
    match desktop {
        Some(true) => install_desktop(f),
        Some(false) => install_cli(f),
        None => {}
    }
}

fn fact<'a>(c: &'a Reported, path: &str, name: &str) -> &'a Declaration {
    let file = c
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no file registered for {path}"));
    let item = c.entries(file).find(|item| item.name == name);
    declaration(item.unwrap_or_else(|| {
        let names: Vec<_> = c.entries(file).map(|item| &item.name).collect();
        panic!("{path} has no entry for {name}, only {names:?}")
    }))
}

fn setting<'a>(c: &'a Reported, path: &str, name: &str) -> &'a SettingContent {
    let row = fact(c, path, name);
    let Some(Content::Setting(setting)) = &row.content else {
        panic!("couldn't read the setting for {name}")
    };
    assert_eq!(row.value, None, "{name}");
    setting
}

fn result<'a>(c: &'a Reported, path: &str, name: &str) -> (&'a str, &'a str, Option<&'a str>) {
    c.result(fact(c, path, name))
}

/// A skill or subagent with only the required fields.
fn named(name: &str) -> String {
    format!("---\nname: {name}\ndescription: example\n---\nbody")
}

/// The current file's declaration takes effect with no other source involved.
const HERE: (&str, &str, Option<&str>) = ("Selected", "Declared here", None);

#[test]
fn zcode_registers_settings_fields_and_events() {
    use layerglass_core::{
        field_sentence, hook_events,
        model::{ConfigDomain, FieldOwner, ToolId},
        setting_sentence,
    };

    let tool = ToolId::try_from("zCode".to_owned()).unwrap();
    for key in [
        "features.memory",
        "plugins.options.<name>",
        "config.defaultModelSelection",
    ] {
        let text = setting_sentence(tool, ConfigDomain::Config, key).unwrap();
        assert!(!text.zh.is_empty() && !text.en.is_empty());
    }
    for (owner, field) in [
        (FieldOwner::Skill, "when_to_use"),
        (FieldOwner::Command, "argument-hint"),
        (FieldOwner::Subagent, "injectAgentsMd"),
        (FieldOwner::Hook, "matcher"),
        (FieldOwner::Plugin, "userConfig"),
        (FieldOwner::McpServer, "isolation"),
        (FieldOwner::Provider, "providerId"),
    ] {
        let text = field_sentence(tool, owner, field).unwrap();
        assert!(!text.zh.is_empty() && !text.en.is_empty());
    }
    let events = hook_events(tool);
    assert_eq!(
        events.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        [
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PermissionRequest",
            "PostToolUse",
            "PostToolUseFailure",
            "Stop",
        ]
    );
    assert!(events.iter().all(|e| e.sentence.is_some()));
}

#[path = "zcode_rules/settings.rs"]
mod settings;

#[path = "zcode_rules/hooks.rs"]
mod hooks;

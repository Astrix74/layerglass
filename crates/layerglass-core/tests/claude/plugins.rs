//! Checks how the tool records plugin installation and enabled states and where components and
//! their declarations come from.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Group, Item, KindId, MarkKind, PluginState, Report, Source};
use layerglass_core::scan;

fn items(report: &Report, kind: KindId) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == kind)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn named<'a>(items: &[&'a Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no item named {name}"))
}

fn plugin_of(item: &Item) -> &layerglass_core::model::Plugin {
    match &item.detail {
        Detail::Plugin(p) => p,
        other => panic!("not a plugin: {other:?}"),
    }
}

/// Builds the plugin's installation path from its marketplace, name, and version. `records` writes
/// the installation entries.
fn install(f: &Fixture, id: &str, version: &str) -> std::path::PathBuf {
    let (name, market) = id.split_once('@').expect("an id");
    f.path(&format!(".claude/plugins/cache/{market}/{name}/{version}"))
}

fn records(f: &Fixture, rows: &[(&str, &str, &str)]) {
    let list: Vec<String> = rows
        .iter()
        .map(|(id, version, scope)| {
            let project = if *scope == "user" {
                String::new()
            } else {
                r#""projectPath": "/somewhere", "#.to_owned()
            };
            format!(
                r#""{id}": [{{ "scope": "{scope}", {project}"installPath": "{}", "version": "{version}" }}]"#,
                install(f, id, version).display()
            )
        })
        .collect();
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ {} }} }}"#,
            list.join(", ")
        ),
    );
    // Content tests explicitly enable installed personal plugins. An installation record alone
    // doesn't enable a plugin.
    let enabled: serde_json::Map<String, serde_json::Value> = rows
        .iter()
        .filter(|(_, _, scope)| *scope == "user")
        .map(|(id, _, _)| ((*id).to_owned(), serde_json::Value::Bool(true)))
        .collect();
    f.home(
        ".claude/settings.json",
        &serde_json::json!({"enabledPlugins":enabled}).to_string(),
    );
}

#[test]
fn a_plugin_is_on_or_off_by_what_settings_say_and_lists_under_its_marketplace() {
    let f = Fixture::new();
    records(
        &f,
        &[
            ("on@market", "1.0.0", "user"),
            ("off@market", "2.0.0", "user"),
            ("byself@other", "3.0.0", "user"),
            ("elsewhere@market", "1.0.0", "project"),
        ],
    );
    for (id, version) in [
        ("on@market", "1.0.0"),
        ("off@market", "2.0.0"),
        ("byself@other", "3.0.0"),
    ] {
        let name = id.split('@').next().expect("name");
        let root = install(&f, id, version);
        let rel = root.strip_prefix(&f.roots.home).expect("under home");
        f.home(
            &format!("{}/.claude-plugin/plugin.json", rel.display()),
            &format!(r#"{{ "name": "{name}", "description": "About {name}", "license": "MIT" }}"#),
        );
    }
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "on@market": true, "off@market": false, "gone@market": true } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let names: Vec<&str> = plugins.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["gone", "off", "on", "byself"]);
    assert_eq!(plugin_of(named(&plugins, "on")).state, PluginState::On);
    assert_eq!(plugin_of(named(&plugins, "off")).state, PluginState::Off);
    // The installation record stays on the plugin page, but components don't load unless a setting
    // enables the plugin.
    assert_eq!(
        plugin_of(named(&plugins, "byself")).state,
        PluginState::NoSwitch
    );
    // The configuration enables the plugin, but its installed files are missing from the temporary
    // machine.
    assert_eq!(
        plugin_of(named(&plugins, "gone")).state,
        PluginState::Missing
    );
    let on = plugin_of(named(&plugins, "on"));
    assert_eq!(on.marketplace, "market");
    assert_eq!(on.version.as_deref(), Some("1.0.0"));
    assert_eq!(on.description.as_deref(), Some("About on"));
    assert_eq!(on.fields[0].name, "license");
    assert!(on.record.is_some());
    assert_eq!(on.switches[0].text, "settings.json: true");
    // A project-scoped installation belongs only to the project in its record.
    assert!(!names.contains(&"elsewhere"));
}

#[test]
fn only_the_recorded_version_counts_and_what_an_off_plugin_brings_is_not_listed() {
    let f = Fixture::new();
    records(&f, &[("a@m", "2.0.0", "user"), ("b@m", "1.0.0", "user")]);
    f.home(
        ".claude/plugins/cache/m/a/1.0.0/skills/old/SKILL.md",
        "---\ndescription: left behind\n---\n",
    );
    f.home(
        ".claude/plugins/cache/m/a/2.0.0/skills/new/SKILL.md",
        "---\ndescription: current\n---\n",
    );
    f.home(
        ".claude/plugins/cache/m/b/1.0.0/skills/hidden/SKILL.md",
        "---\ndescription: off\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "a@m": true, "b@m": false } }"#,
    );
    let scan = scan(&f.roots);
    let skills = items(scan.report(), KindId::Skills);
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["new"]);
    assert_eq!(skills[0].source, Source::Plugin);
    assert!(skills[0].plugin.is_some());
}

#[test]
fn a_language_server_can_be_written_in_the_marketplace_entry_or_the_plugins_files() {
    let f = Fixture::new();
    records(
        &f,
        &[
            ("rust@official", "1.0.0", "user"),
            ("go@official", "1.0.0", "user"),
        ],
    );
    let market = f.path(".claude/plugins/marketplaces/official");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "official": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        ".claude/plugins/marketplaces/official/.claude-plugin/marketplace.json",
        r#"{ "name": "official", "plugins": [
          { "name": "rust", "description": "Rust", "strict": false,
            "lspServers": { "rust-analyzer": {
              "command": "rust-analyzer",
              "args": ["--stdio"],
              "extensionToLanguage": { ".rs": "rust" },
              "startupTimeout": 5000
            } } }
        ] }"#,
    );
    // The official plugin's test directory has no .lsp.json.
    f.home(
        ".claude/plugins/cache/official/rust/1.0.0/README.md",
        "# Rust\n",
    );
    f.home(
        ".claude/plugins/cache/official/go/1.0.0/.lsp.json",
        r#"{ "gopls": { "command": "gopls", "extensionToLanguage": { ".go": "go" } } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let servers = items(report, KindId::CodeIntelligence);
    let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["gopls", "rust-analyzer"]);
    let rust = named(&servers, "rust-analyzer");
    let Detail::LanguageServer(server) = &rust.detail else {
        panic!("not a server");
    };
    assert_eq!(server.command, "rust-analyzer --stdio");
    assert_eq!(server.languages[0].extension, ".rs");
    assert_eq!(server.languages[0].language, "rust");
    assert_eq!(server.fields[0].name, "startupTimeout");
    assert!(rust.lines.is_some());
    // The marketplace entry supplies declarations for a plugin without its own manifest.
    let plugins = items(report, KindId::Plugins);
    assert_eq!(
        plugin_of(named(&plugins, "rust")).description.as_deref(),
        Some("Rust")
    );
}

#[test]
fn a_language_server_written_twice_is_labelled_only_where_the_one_that_counts_is_written() {
    let f = Fixture::new();
    records(&f, &[("go@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/go/1.0.0";
    f.home(
        &format!("{root}/.lsp.json"),
        r#"{ "gopls": { "command": "gopls-old", "extensionToLanguage": { ".go": "go" } } }"#,
    );
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "go", "lspServers": { "gopls": { "command": "gopls", "extensionToLanguage": { ".go": "go" } } } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let servers = items(report, KindId::CodeIntelligence);
    assert_eq!(servers.len(), 1);
    let Detail::LanguageServer(server) = &servers[0].detail else {
        panic!("not a server");
    };
    // Read .lsp.json before the plugin manifest. Manifest declarations override servers with the
    // same name.
    assert_eq!(server.command, "gopls");
    let labels = |file: &str| {
        let view = scan.read_file(file).expect("view");
        view.marks
            .iter()
            .filter(|m| m.kind == MarkKind::Defines)
            .count()
    };
    assert_eq!(labels(&servers[0].file), 1);
    // The overridden declaration shares an ID with the manifest version. Marking the old location
    // would jump from the wrong file to the new definition.
    let plugins = items(report, KindId::Plugins);
    let folder = plugin_of(named(&plugins, "go"))
        .folder
        .as_ref()
        .expect("folder");
    let replaced = folder
        .entries
        .iter()
        .find(|e| e.name == ".lsp.json")
        .and_then(|e| e.file.as_deref())
        .expect("the file is listed");
    assert_ne!(replaced, servers[0].file);
    assert_eq!(labels(replaced), 0);
}

#[test]
fn a_manifest_can_add_to_skills_and_replace_commands() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "named", "skills": "./extra", "commands": { "inline": { "content": "Say hi", "description": "Greets", "argumentHint": "[who]" }, "fromfile": { "source": "./cmd/x.md" } } }"#,
    );
    f.home(
        &format!("{root}/skills/one/SKILL.md"),
        "---\nname: renamed\n---\nFirst line.\n",
    );
    f.home(
        &format!("{root}/extra/two/SKILL.md"),
        "---\ndescription: Two\n---\n",
    );
    f.home(&format!("{root}/extra/../commands/ignored.md"), "ignored\n");
    f.home(
        &format!("{root}/cmd/x.md"),
        "---\ndescription: From a file\n---\n",
    );
    let scan = scan(&f.roots);
    let skills = items(scan.report(), KindId::Skills);
    let of = |name: &str| match &named(&skills, name).detail {
        Detail::Skill(s) => s,
        other => panic!("not a skill: {other:?}"),
    };
    // Components use the name in the plugin manifest as their namespace.
    assert_eq!(of("renamed").command, "/named:renamed");
    assert_eq!(of("renamed").description.as_deref(), Some("First line."));
    assert_eq!(of("two").command, "/named:two");
    assert_eq!(of("inline").command, "/named:inline [who]");
    assert_eq!(of("inline").description.as_deref(), Some("Greets"));
    assert!(named(&skills, "inline").lines.is_some());
    assert_eq!(of("fromfile").description.as_deref(), Some("From a file"));
    assert_eq!(named(&skills, "fromfile").group, Group::Commands);
    // An explicit command map determines which items load and replaces default discovery in
    // commands/.
    assert!(!skills.iter().any(|s| s.name == "ignored"));
}

#[test]
fn a_path_outside_the_plugin_does_not_load() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p", "skills": "../../../../../secret" }"#,
    );
    f.home(
        ".claude/plugins/secret/s/SKILL.md",
        "---\ndescription: Outside\n---\n",
    );
    let scan = scan(&f.roots);
    assert!(items(scan.report(), KindId::Skills).is_empty());
}

#[test]
fn the_folder_holds_every_file_and_marks_what_each_defines() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p" }"#,
    );
    f.home(
        &format!("{root}/skills/one/SKILL.md"),
        "---\ndescription: One\n---\n",
    );
    f.home(&format!("{root}/README.md"), "# Read me\n");
    f.home(&format!("{root}/.in_use"), "");
    f.home(&format!("{root}/.git/config"), "[core]\n");
    f.home(&format!("{root}/node_modules/x/index.js"), "x\n");
    f.bytes(&format!("{root}/logo.png"), &[0, 1, 2, 3]);
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let folder = plugin_of(named(&plugins, "p"))
        .folder
        .as_ref()
        .expect("folder");
    // Flatten the initial preview into one list in display order, with each subdirectory
    // immediately followed by its preloaded entries.
    let tree: Vec<(&str, u32)> = folder
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.depth))
        .collect();
    assert_eq!(
        tree,
        [
            (".claude-plugin", 0),
            ("plugin.json", 1),
            ("node_modules", 0),
            ("skills", 0),
            ("one", 1),
            ("SKILL.md", 2),
            ("README.md", 0),
            ("logo.png", 0)
        ]
    );
    // The initial preview lists dependency directories by name. Show their contents only when the
    // user expands them.
    assert!(folder.entries[2].unlisted);
    assert_eq!(folder.entries[3].depth, 0);
    let skill = &folder.entries[5];
    let skills = items(report, KindId::Skills);
    assert_eq!(skill.item.as_deref(), Some(skills[0].id.as_str()));
    // The manifest represents the plugin itself and needs no marker for a separate item definition.
    assert_eq!(folder.entries[1].item, None);
    let logo = folder.entries[7].file.as_deref().expect("a file");
    let meta = report
        .files
        .iter()
        .find(|m| m.id == logo)
        .expect("registered");
    assert_eq!(meta.state, layerglass_core::model::FileState::Binary);
}

#[test]
fn a_skill_folder_with_a_manifest_is_a_plugin() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/kit/.claude-plugin/plugin.json",
        r#"{ "name": "kit", "description": "A kit" }"#,
    );
    f.home(
        ".claude/skills/kit/SKILL.md",
        "---\ndescription: Root skill\n---\n",
    );
    f.home(
        ".claude/skills/plain/SKILL.md",
        "---\ndescription: Plain\n---\n",
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let kit = plugin_of(named(&plugins, "kit"));
    assert_eq!(kit.plugin_id, "kit@skills-dir");
    assert_eq!(kit.marketplace, "skills-dir");
    assert_eq!(kit.state, PluginState::On);
    let skills = items(report, KindId::Skills);
    let Detail::Skill(root) = &named(&skills, "kit").detail else {
        panic!("not a skill");
    };
    assert_eq!(root.command, "/kit:kit");
    assert_eq!(named(&skills, "kit").source, Source::Plugin);
    assert_eq!(named(&skills, "plain").source, Source::User);
}

#[test]
fn the_administrators_switch_wins_and_a_secret_in_a_manifest_stays_masked() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p", "userConfig": { "api_key": "sk-plugin-demo-1234567890abcdef" } }"#,
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{ "enabledPlugins": { "p@m": false } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let p = plugin_of(named(&plugins, "p"));
    assert_eq!(p.state, PluginState::Off);
    assert_eq!(p.switches.len(), 2);
    assert!(p.switches[0].text.contains("managed-settings.json"));
    let json = serde_json::to_string(report).expect("json");
    assert!(!json.contains("sk-plugin-demo"));
}

#[test]
fn a_relative_source_loads_from_the_marketplace_and_cant_leave_it() {
    let f = Fixture::new();
    let market = f.path(".claude/plugins/marketplaces/local");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "local": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        ".claude/plugins/marketplaces/local/.claude-plugin/marketplace.json",
        r#"{ "name": "local", "plugins": [
          { "name": "here", "source": "./plugins/here" },
          { "name": "whole", "source": "." },
          { "name": "away", "source": "./../../.." }
        ] }"#,
    );
    f.home(
        ".claude/plugins/marketplaces/local/plugins/here/skills/a/SKILL.md",
        "---\ndescription: A\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "here@local": true, "whole@local": true, "away@local": true } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let here = plugin_of(named(&plugins, "here"));
    assert_eq!(here.state, PluginState::On);
    assert_eq!(
        here.folder.as_ref().map(|d| d.path.as_str()),
        Some("~/.claude/plugins/marketplaces/local/plugins/here")
    );
    assert_eq!(plugin_of(named(&plugins, "whole")).state, PluginState::On);
    assert_eq!(
        plugin_of(named(&plugins, "away")).state,
        PluginState::Missing
    );
    assert!(plugin_of(named(&plugins, "away")).folder.is_none());
}

#[test]
fn a_project_needs_an_install_for_plugins_from_a_downloaded_marketplace() {
    let f = Fixture::new();
    // Claude Code downloaded one marketplace. The user added the other from a local folder.
    let downloaded = f.path(".claude/plugins/marketplaces/git");
    let folder = f.path("market");
    let known = serde_json::json!({
        "git": {"installLocation": downloaded}, "folder": {"installLocation": folder}
    });
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &known.to_string(),
    );
    for place in [".claude/plugins/marketplaces/git", "market"] {
        f.home(
            &format!("{place}/.claude-plugin/marketplace.json"),
            r#"{"plugins":[{"name":"p","source":"./p"}]}"#,
        );
        f.home(
            &format!("{place}/p/skills/a/SKILL.md"),
            "---\ndescription: A\n---\n",
        );
    }
    let state = serde_json::json!({"projects": {f.path("work/app").to_str().unwrap(): {
        "lastSessionId": "fixture", "hasTrustDialogAccepted": true
    }}});
    f.home(".claude.json", &state.to_string());
    f.home(
        "work/app/.claude/settings.json",
        r#"{"enabledPlugins":{"p@git":true,"p@folder":true}}"#,
    );
    let state_of = |id: &str| {
        let scan = scan(&f.roots);
        let project = &scan.report().tools[0].setups[0].projects[0];
        let plugins = project
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::Plugins)
            .unwrap();
        plugins
            .items
            .iter()
            .map(plugin_of)
            .find(|plugin| plugin.plugin_id == id)
            .unwrap()
            .state
    };
    assert_eq!(state_of("p@git"), PluginState::Missing);
    assert_eq!(state_of("p@folder"), PluginState::On);
    // When the project's local settings enable the plugin, it still loads from its marketplace
    // location.
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{"enabledPlugins":{"p@git":true}}"#,
    );
    assert_eq!(state_of("p@git"), PluginState::On);
}

#[test]
fn a_relative_source_that_links_out_of_the_marketplace_does_not_load() {
    let f = Fixture::new();
    let market = f.path("dev/market");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "local": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        "dev/market/.claude-plugin/marketplace.json",
        r#"{ "name": "local", "plugins": [
          { "name": "linked", "source": "./linked" },
          { "name": "within", "source": "./within" }
        ] }"#,
    );
    // `linked` points to a sibling of the marketplace directory. `within` points inside it.
    f.home(
        "dev/elsewhere/skills/a/SKILL.md",
        "---\ndescription: A\n---\n",
    );
    f.link(&f.path("dev/elsewhere"), "dev/market/linked");
    f.home(
        "dev/market/plugins/real/skills/b/SKILL.md",
        "---\ndescription: B\n---\n",
    );
    f.link(&f.path("dev/market/plugins/real"), "dev/market/within");
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "linked@local": true, "within@local": true } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    assert_eq!(
        plugin_of(named(&plugins, "linked")).state,
        PluginState::Missing
    );
    assert!(plugin_of(named(&plugins, "linked")).folder.is_none());
    assert_eq!(plugin_of(named(&plugins, "within")).state, PluginState::On);
    let skills: Vec<&str> = items(report, KindId::Skills)
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(skills, ["b"]);
}

#[test]
fn an_entry_that_clashes_with_the_manifest_keeps_the_plugin_from_loading() {
    let f = Fixture::new();
    records(&f, &[("p@official", "1.0.0", "user")]);
    let market = f.path(".claude/plugins/marketplaces/official");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "official": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        ".claude/plugins/marketplaces/official/.claude-plugin/marketplace.json",
        r#"{ "plugins": [{ "name": "p", "strict": false, "skills": ["./more"] }] }"#,
    );
    let root = ".claude/plugins/cache/official/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p" }"#,
    );
    f.home(
        &format!("{root}/skills/one/SKILL.md"),
        "---\ndescription: One\n---\n",
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    assert_eq!(plugin_of(named(&plugins, "p")).state, PluginState::Conflict);
    assert!(items(report, KindId::Skills).is_empty());
}

#[test]
fn a_plugin_off_by_default_starts_when_a_plugin_that_is_on_needs_it() {
    let f = Fixture::new();
    records(
        &f,
        &[
            ("a@m", "1.0.0", "user"),
            ("b@m", "1.0.0", "user"),
            ("c@m", "1.0.0", "user"),
            ("d@m", "1.0.0", "user"),
        ],
    );
    let plugin = |name: &str, text: &str| {
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/.claude-plugin/plugin.json"),
            text,
        );
    };
    plugin("a", r#"{ "name": "a", "dependencies": ["b"] }"#);
    plugin(
        "b",
        r#"{ "name": "b", "defaultEnabled": false, "dependencies": [{ "name": "c", "marketplace": "m" }] }"#,
    );
    plugin("c", r#"{ "name": "c", "defaultEnabled": false }"#);
    plugin("d", r#"{ "name": "d", "defaultEnabled": false }"#);
    f.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"a@m":true}}"#,
    );
    let scan = scan(&f.roots);
    let plugins = items(scan.report(), KindId::Plugins);
    assert_eq!(plugin_of(named(&plugins, "b")).state, PluginState::On);
    assert_eq!(plugin_of(named(&plugins, "c")).state, PluginState::On);
    assert_eq!(plugin_of(named(&plugins, "d")).state, PluginState::NoSwitch);
}

#[test]
fn a_plugin_woken_by_a_dependency_still_doesnt_load_when_its_entry_clashes() {
    let f = Fixture::new();
    records(
        &f,
        &[
            ("a@official", "1.0.0", "user"),
            ("b@official", "1.0.0", "user"),
        ],
    );
    let market = f.path(".claude/plugins/marketplaces/official");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "official": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        ".claude/plugins/marketplaces/official/.claude-plugin/marketplace.json",
        r#"{ "plugins": [{ "name": "b", "strict": false, "skills": ["./more"] }] }"#,
    );
    let root = |name: &str| format!(".claude/plugins/cache/official/{name}/1.0.0");
    f.home(
        &format!("{}/.claude-plugin/plugin.json", root("a")),
        r#"{ "name": "a", "dependencies": ["b"] }"#,
    );
    f.home(
        &format!("{}/.claude-plugin/plugin.json", root("b")),
        r#"{ "name": "b", "defaultEnabled": false }"#,
    );
    f.home(
        &format!("{}/skills/one/SKILL.md", root("b")),
        "---\ndescription: One\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"a@official":true}}"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    assert_eq!(plugin_of(named(&plugins, "a")).state, PluginState::On);
    assert_eq!(plugin_of(named(&plugins, "b")).state, PluginState::Conflict);
    assert!(items(report, KindId::Skills).is_empty());
}

#[test]
fn a_symlink_out_of_the_plugin_doesnt_load() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p", "skills": "./out" }"#,
    );
    f.home("elsewhere/s/SKILL.md", "---\ndescription: Outside\n---\n");
    f.link(&f.path("elsewhere"), &format!("{root}/out"));
    let scan = scan(&f.roots);
    assert!(items(scan.report(), KindId::Skills).is_empty());
}

#[test]
fn one_command_listed_twice_is_one_row_and_a_refused_source_is_none() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p", "commands": { "a": { "source": "./x.md" }, "b": { "source": "./x.md" }, "c": { "source": "x.md" }, "d": { "source": "../x.md" } } }"#,
    );
    f.home(&format!("{root}/x.md"), "Body\n");
    let scan = scan(&f.roots);
    let skills = items(scan.report(), KindId::Skills);
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["a"]);
}

#[test]
fn inside_a_plugin_the_reserved_names_load() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/skills/anthropic-skills/SKILL.md"),
        "---\ndescription: Mine\n---\n",
    );
    let scan = scan(&f.roots);
    let skills = items(scan.report(), KindId::Skills);
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "anthropic-skills");
}

#[test]
fn a_huge_folder_is_cut_and_a_dotenv_is_never_opened() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        &format!("{root}/a/.env"),
        "DATABASE_URL=postgres://user:pass@host/db\n",
    );
    for i in 0..1100 {
        f.home(&format!("{root}/a/{i}.txt"), "x\n");
        f.home(&format!("{root}/b/{i}.txt"), "x\n");
    }
    f.home(&format!("{root}/c/never.txt"), "x\n");
    let scan = scan(&f.roots);
    let report = scan.report();
    let plugins = items(report, KindId::Plugins);
    let folder = plugin_of(named(&plugins, "p"))
        .folder
        .as_ref()
        .expect("folder");
    assert!(folder.cut);
    assert!(folder.files <= 2000);
    assert!(!report.files.iter().any(|m| m.name == "never.txt"));
    let env = report
        .files
        .iter()
        .find(|m| m.name == ".env")
        .expect("listed");
    assert_eq!(env.state, layerglass_core::model::FileState::Sensitive);
    assert!(scan.read_file(&env.id).expect("view").text.is_empty());
}

#[test]
fn a_wide_folder_can_be_paged_to_the_last_sorted_file() {
    let f = Fixture::new();
    records(&f, &[("p@m", "1.0.0", "user")]);
    let root = ".claude/plugins/cache/m/p/1.0.0";
    for index in (0..1999).rev() {
        f.home(&format!("{root}/{index:04}.txt"), "line\n");
    }
    for count in 1999..=2001u32 {
        if count > 1999 {
            f.home(&format!("{root}/{:04}.txt", count - 1), "line\n");
        }
        let scanned = scan(&f.roots);
        let plugins = items(scanned.report(), KindId::Plugins);
        let folder = plugin_of(named(&plugins, "p"))
            .folder
            .as_ref()
            .expect("folder");
        // The scan prepares only a configuration preview. Opening the directory lets the user page
        // through every file in order.
        assert!(folder.cut);
        let mut offset = 0;
        let mut seen = 0u32;
        loop {
            let page = scanned.directory_page(&folder.id, offset).unwrap();
            for row in page.rows {
                assert_eq!(row.name, format!("{seen:04}.txt"));
                if seen + 1 == count {
                    assert!(row.report_file.is_none());
                    assert_eq!(scanned.file_page(&row.id, 0, false).unwrap().text, "line\n");
                }
                seen += 1;
            }
            let Some(next) = page.next else { break };
            offset = next;
        }
        assert_eq!(seen, count);
    }
}

#[test]
fn plugin_labels_and_report_fields_mask_token_shaped_names() {
    let f = Fixture::new();
    let token = format!("sk-{}", "a".repeat(31));
    let market = format!("sk-{}", "b".repeat(31));
    let id = format!("{token}@{market}");
    f.home(
        &format!(".claude/skills/{token}/SKILL.md"),
        &format!("---\nname: {token}\ndescription: local fixture\n---\n"),
    );
    f.home(
        &format!(".claude/skills/{token}/{market}.txt"),
        "synthetic contents",
    );
    records(&f, &[(&id, "1.0", "user")]);
    let report = scan(&f.roots);
    let item = report.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Plugins)
        .unwrap()
        .items
        .first()
        .unwrap();
    assert!(!item.name.contains(&token));
    let value = serde_json::to_value(report.report()).unwrap();
    fn leaking_fields(v: &serde_json::Value, key: &str, names: &mut Vec<String>, path: &str) {
        match v {
            serde_json::Value::String(s) if s.contains(key) => names.push(path.to_owned()),
            serde_json::Value::Array(a) => {
                for v in a {
                    leaking_fields(v, key, names, path);
                }
            }
            serde_json::Value::Object(o) => {
                for (k, v) in o {
                    if k.contains(key) {
                        names.push(format!("{path}.key"));
                    }
                    leaking_fields(
                        v,
                        key,
                        names,
                        &format!("{path}.{}", if k.contains(key) { "masked" } else { k }),
                    );
                }
            }
            _ => {}
        }
    }
    let mut names = vec![];
    leaking_fields(&value, &token, &mut names, "report");
    leaking_fields(&value, &market, &mut names, "report");
    names.sort();
    names.dedup();
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn invalid_language_server_sources_are_not_empty_successes() {
    for (input, count) in [
        ("{}", 0),
        ("[]", 1),
        (r#"{"go":{}}"#, 1),
        (
            r#"{"go":{"extensionToLanguage":{"go":"go"},"command":"gopls"}}"#,
            1,
        ),
        (
            r#"{"go":{"extensionToLanguage":{".go":""},"command":"gopls"}}"#,
            1,
        ),
        ("{", 1),
        (
            r#"{"go":{"extensionToLanguage":{".go":"go"},"command":"gopls"}}"#,
            0,
        ),
    ] {
        let f = Fixture::new();
        records(&f, &[("go@m", "1.0.0", "user")]);
        f.home(".claude/plugins/cache/m/go/1.0.0/.lsp.json", input);
        let s = scan(&f.roots);
        let issues = layerglass_core::rules::setup_diagnostics(s.report(), &[]);
        let found = issues
            .iter()
            .flat_map(|group| &group.diagnostics)
            .filter(|d| {
                d.kind == KindId::CodeIntelligence || d.affected.contains(&KindId::CodeIntelligence)
            })
            .count();
        assert_eq!(found, count, "{input}");
    }
}

#[test]
fn two_enabled_language_servers_sharing_one_extension_have_one_actionable_conflict() {
    let f = Fixture::new();
    records(&f, &[("go@m", "1.0.0", "user")]);
    let path = ".claude/plugins/cache/m/go/1.0.0/.lsp.json";
    for (extension, count) in [(".go", 1), (".mod", 0)] {
        let servers = serde_json::json!({
            "go":{"command":"gopls","extensionToLanguage":{".go":"go"}},
            "other":{"command":"other","extensionToLanguage":{(extension):"go",".work":"go"}}
        });
        f.home(path, &serde_json::to_string_pretty(&servers).unwrap());
        let snapshot = scan(&f.roots);
        let groups = layerglass_core::rules::setup_diagnostics(snapshot.report(), &[]);
        let issues: Vec<_> = groups
            .iter()
            .flat_map(|g| &g.diagnostics)
            .filter(|d| d.kind == KindId::CodeIntelligence)
            .collect();
        assert_eq!(issues.len(), count);
        if let Some(issue) = issues.first() {
            assert_eq!(issue.related.len(), 1);
            assert_ne!(issue.source.item, issue.related[0].item);
            assert_ne!(issue.source.lines, issue.related[0].lines);
        }
    }
}

fn manifest_state(version: &str, manifest: &str) -> PluginState {
    let f = Fixture::new();
    if !version.is_empty() {
        f.system(
            &format!("opt/homebrew/Caskroom/claude-code/{version}/claude"),
            "",
        );
    }
    records(&f, &[("demo@m", "1.0.0", "user")]);
    f.home(
        ".claude/plugins/cache/m/demo/1.0.0/.claude-plugin/plugin.json",
        manifest,
    );
    let s = scan(&f.roots);
    plugin_of(named(&items(s.report(), KindId::Plugins), "demo")).state
}

#[test]
fn claude_plugin_checks_known_engine_ranges() {
    for (range, expected) in [
        (">=2.1.400", PluginState::Incompatible),
        ("2.1.357", PluginState::Incompatible),
        ("2.1.358", PluginState::On),
        (">=2.1.300 <2.1.358", PluginState::Incompatible),
        (">=2.1.400 || ^2.1.300", PluginState::On),
        ("2.1.300 || 3.0.0", PluginState::Incompatible),
        ("not-a-range", PluginState::On),
    ] {
        let manifest =
            serde_json::json!({"name":"demo","engines":{"claude-code":range}}).to_string();
        assert_eq!(manifest_state("2.1.358", &manifest), expected, "{range}");
        assert_eq!(manifest_state("", &manifest), PluginState::On);
    }
}

#[test]
fn claude_strict_plugin_objects_reject_unknown_keys_only_on_known_versions() {
    for field in [
        r#""userConfig":{"mode":{"type":"string","typo":true}}"#,
        r#""channels":[{"server":"docs","typo":1}]"#,
        r#""channels":[{"server":"docs","userConfig":{"mode":{"typo":true}}}]"#,
        r#""lspServers":{"docs":{"command":"x","typo":1}}"#,
        r#""monitors":[{"name":"demo","command":"x","description":"Test","typo":true}]"#,
    ] {
        let manifest = format!(r#"{{"name":"demo",{field}}}"#);
        assert_eq!(
            manifest_state("2.1.358", &manifest),
            PluginState::Invalid,
            "{field}"
        );
        assert_eq!(manifest_state("2.1.359", &manifest), PluginState::On);
    }
    assert_eq!(
        manifest_state(
            "2.1.358",
            r#"{"name":"demo","typo":1,"userConfig":{"mode":{"type":"string","required":true}}}"#
        ),
        PluginState::On
    );
}

#[test]
fn strict_entries_in_lsp_lists_use_the_same_keys() {
    let manifest = r#"{"name":"demo","lspServers":["./servers.json",{"docs":{"command":"test","extensionToLanguage":{".md":"md"},"typo":true}}]}"#;
    assert_eq!(manifest_state("2.1.358", manifest), PluginState::Invalid);
}

#[test]
fn experimental_monitor_entries_are_strict() {
    let manifest = r#"{"name":"demo","experimental":{"monitors":[{"name":"demo","command":"test","description":"Test","typo":true}]}}"#;
    assert_eq!(manifest_state("2.1.358", manifest), PluginState::Invalid);
}

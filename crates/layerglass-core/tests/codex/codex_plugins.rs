//! Portable plugins load components from fixed directories. OpenAI extensions and project switches
//! retain their own sources.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, PluginState, Setup, ToolId};
use layerglass_core::{Scan, rules, scan, search};

const ROOT: &str = ".codex/plugins/cache/local/example/1.0.0";

#[test]
fn a_numeric_file_cannot_hide_the_newest_installed_plugin_directory() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[plugins.\"example@local\"]\nenabled = true\n",
    );
    for version in ["1.2.0", "1.10.0"] {
        f.home(
            &format!(".codex/plugins/cache/local/example/{version}/.codex-plugin/plugin.json"),
            &format!(r#"{{"name":"example","version":"{version}"}}"#),
        );
    }
    f.home(".codex/plugins/cache/local/example/9.0.0", "plain file");
    let s = scan(&f.roots);
    let loaded = plugin(&s);
    assert_eq!(loaded.version.as_deref(), Some("1.10.0"));
    assert!(loaded.folder.as_ref().unwrap().path.ends_with("/1.10.0"));
}

#[test]
fn plugin_cache_prefers_local_and_compares_other_valid_directory_names() {
    for (versions, expected) in [
        (&["8.0.0", "local", "zulu"][..], "local"),
        (&["blue", "red", "z bad", "非法"][..], "red"),
        (&["1.0.0-rc.10", "1.0.0-rc.2"][..], "1.0.0-rc.10"),
        (&["2.0.0+10", "2.0.0+2"][..], "2.0.0+10"),
        (&["2.0.0", "3-dev"][..], "3-dev"),
    ] {
        let f = Fixture::new();
        enable(&f);
        for version in versions {
            f.home(
                &format!(".codex/plugins/cache/local/example/{version}/.codex-plugin/plugin.json"),
                &format!(r#"{{"name":"example","version":"{version}"}}"#),
            );
        }
        let result = scan(&f.roots);
        assert_eq!(
            plugin(&result).version.as_deref(),
            Some(expected),
            "{versions:?}"
        );
    }
}

#[test]
fn switching_cache_updates_components_diagnostics_sources_and_search_together() {
    let f = Fixture::new();
    enable(&f);
    for (version, label, obsolete) in [
        ("1.0.0", "vintage", "current"),
        ("local", "current", "vintage"),
    ] {
        let root = format!(".codex/plugins/cache/local/example/{version}");
        f.home(&format!("{root}/.codex-plugin/plugin.json"),
            &r#"{"name":"example","hooks":{"Stop":[{"hooks":[{"type":"command","command":"LABEL-hook"}]}]}}"#.replace("LABEL", label));
        f.home(
            &format!("{root}/skills/label/SKILL.md"),
            &format!("---\nname: {label}\ndescription: {label}\n---\n"),
        );
        f.home(
            &format!("{root}/.mcp.json"),
            &r#"{"mcpServers":{"LABEL":{"command":"LABEL"}}}"#.replace("LABEL", label),
        );
        let snapshot = scan(&f.roots);
        let report = snapshot.report();
        let setup = setup(&snapshot);
        for kind in [KindId::CodexSkills, KindId::CodexMcp, KindId::CodexHooks] {
            let entries = &setup.kinds.iter().find(|k| k.id == kind).unwrap().items;
            assert_eq!(entries.len(), 1, "{kind:?}");
            let entry = &entries[0];
            assert!(
                entry.name.contains(label)
                    || matches!(&entry.detail, Detail::Hook(h) if h.runs.contains(label))
            );
            let source = report.files.iter().find(|f| f.id == entry.file).unwrap();
            assert!(source.path.contains(&root));
        }
        let find = |q| {
            search::search(
                report,
                &[],
                &search::read_query(q),
                &[],
                None,
                layerglass_core::model::Language::En,
            )
        };
        assert!(!find(label).is_empty());
        assert!(find(obsolete).is_empty());
        let diagnostics = serde_json::to_string(&rules::setup_diagnostics(report, &[])).unwrap();
        assert!(!diagnostics.contains(obsolete));
    }
}

fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

fn plugin(scan: &Scan) -> &layerglass_core::model::Plugin {
    let item = &setup(scan)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexPlugins)
        .expect("plugins")
        .items[0];
    let Detail::Plugin(plugin) = &item.detail else {
        panic!("plugin")
    };
    plugin
}

fn file(f: &Fixture, path: &str, text: &str) {
    f.home(&format!("{ROOT}/{path}"), text);
}

fn enable(f: &Fixture) {
    f.home(
        ".codex/config.toml",
        "[plugins.\"example@local\"]\nenabled = true\n",
    );
}

#[test]
fn portable_identity_components_and_inline_settings_keep_their_own_sources() {
    let f = Fixture::new();
    enable(&f);
    file(
        &f,
        "plugin.json",
        r#"{
      "$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
      "name":"example","version":"1.0.0","description":"Portable description",
      "extensions":{"com.openai":{
        "apps":"./.app.json","interface":{"displayName":"Inline interface","defaultPrompt":["One","Two"]},
        "hooks":{"Stop":[{"hooks":[{"type":"command","command":"inline-hook"}]}]}
      }}
    }"#,
    );
    file(
        &f,
        ".codex-plugin/plugin.json",
        r#"{"name":"wrong","description":"Overlay description","version":"9.0.0","skills":"./other-skills","mcpServers":"./other-mcp.json","interface":{"displayName":"Old interface"},"hooks":{"Stop":[{"hooks":[{"type":"command","command":"overlay-hook"}]}]}}"#,
    );
    file(
        &f,
        ".app.json",
        r#"{"apps":{"registered":{"id":"plugin_asdk_app_example","api_key":"app-secret"}}}"#,
    );
    file(
        &f,
        "mcp.json",
        r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json","mcpServers":{"portable":{"type":"streamable-http","url":"https://example.com/mcp"}}}"#,
    );
    file(
        &f,
        "other-mcp.json",
        r#"{"mcpServers":{"overlay":{"command":"wrong"}}}"#,
    );
    file(
        &f,
        "skills/main/SKILL.md",
        "---\nname: portable-skill\ndescription: Main skill\n---\n# Main\n",
    );
    file(
        &f,
        "other-skills/old/SKILL.md",
        "---\nname: overlay-skill\ndescription: Old skill\n---\n# Old\n",
    );
    let scan = scan(&f.roots);
    let plugin = plugin(&scan);
    assert_eq!(plugin.version.as_deref(), Some("1.0.0"));
    assert_eq!(plugin.description.as_deref(), Some("Portable description"));
    let interface = &plugin
        .fields
        .iter()
        .find(|field| field.name == "interface")
        .expect("interface")
        .value;
    assert!(
        interface
            .entries
            .iter()
            .any(|entry| entry.text == "Inline interface")
    );
    assert!(
        !interface
            .entries
            .iter()
            .any(|entry| entry.text == "Old interface")
    );
    let apps = &plugin
        .fields
        .iter()
        .find(|field| field.name == "apps")
        .expect("apps")
        .value;
    let secret = apps
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some("api_key"))
        .expect("secret");
    let source = secret.written.as_ref().expect("source");
    let meta = scan
        .report()
        .files
        .iter()
        .find(|meta| meta.id == source.file)
        .expect("metadata");
    assert!(meta.path.ends_with("/.app.json"));
    assert_eq!(secret.text, "••••••••");
    assert_eq!(
        scan.reveal_secret(&source.file, secret.secret.expect("index"), &meta.revision)
            .expect("reveal"),
        "app-secret"
    );
    let setup = setup(&scan);
    let names = |kind| {
        setup
            .kinds
            .iter()
            .find(|value| value.id == kind)
            .expect("kind")
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(KindId::CodexMcp), ["portable"]);
    assert_eq!(names(KindId::CodexSkills), ["example:portable-skill"]);
    let hooks = &setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks")
        .items;
    assert_eq!(hooks.len(), 1);
    assert!(matches!(&hooks[0].detail, Detail::Hook(hook) if hook.runs == "inline-hook"));
    let opened = scan.read_file(&hooks[0].file).expect("open");
    assert!(
        opened
            .marks
            .iter()
            .any(|mark| mark.item.as_deref() == Some(&hooks[0].id))
    );
}

#[test]
fn absent_inline_settings_use_the_overlay_but_an_empty_object_replaces_it() {
    let f = Fixture::new();
    enable(&f);
    file(
        &f,
        ".codex-plugin/plugin.json",
        r#"{"name":"old-name","description":"Old identity","interface":{"displayName":"Overlay interface"}}"#,
    );
    let root = r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"example","description":"Root identity"}"#;
    file(&f, "plugin.json", root);
    let first = scan(&f.roots);
    assert_eq!(plugin(&first).description.as_deref(), Some("Root identity"));
    assert!(
        plugin(&first)
            .fields
            .iter()
            .any(|field| field.name == "interface")
    );
    file(
        &f,
        "plugin.json",
        &root.replace(
            "\"description\":\"Root identity\"",
            "\"description\":\"Root identity\",\"extensions\":{\"com.openai\":{}}",
        ),
    );
    let second = scan(&f.roots);
    assert!(
        !plugin(&second)
            .fields
            .iter()
            .any(|field| field.name == "interface")
    );
}

/// The start of a portable manifest. `EXTENSION` marks where the OpenAI extension goes inside the
/// `{}` object.
const PORTABLE: &str = r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"example"EXTENSION}"#;

/// Commands run by hooks from enabled plugins.
fn hook_commands(f: &Fixture) -> Vec<String> {
    let scan = scan(&f.roots);
    let kind = setup(&scan)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks);
    kind.into_iter()
        .flat_map(|kind| &kind.items)
        .map(|item| match &item.detail {
            Detail::Hook(hook) => hook.runs.clone(),
            _ => panic!("hook"),
        })
        .collect()
}

#[test]
fn a_portable_plugin_declares_its_hooks_in_its_own_manifest() {
    let hooks = |command: &str| {
        format!(
            r#"{{"hooks":{{"Stop":[{{"hooks":[{{"type":"command","command":"{command}"}}]}}]}}}}"#
        )
    };
    let f = Fixture::new();
    enable(&f);
    file(&f, "hooks/hooks.json", &hooks("default"));
    file(&f, "own.json", &hooks("declared"));
    file(
        &f,
        ".codex-plugin/plugin.json",
        r#"{"name":"example","hooks":"./own.json"}"#,
    );
    // Neither declarations in the compatibility manifest nor default files count.
    file(&f, "plugin.json", &PORTABLE.replace("EXTENSION", ""));
    assert!(hook_commands(&f).is_empty());
    file(
        &f,
        "plugin.json",
        &PORTABLE.replace("EXTENSION", r#","extensions":{"com.openai":{}}"#),
    );
    assert!(hook_commands(&f).is_empty());
    let declared = PORTABLE.replace(
        "EXTENSION",
        r#","extensions":{"com.openai":{"hooks":"./own.json"}}"#,
    );
    file(&f, "plugin.json", &declared);
    assert_eq!(hook_commands(&f), ["declared"]);
    file(&f, "plugin.json", "{}");
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    assert_eq!(hook_commands(&f), ["default"]);
}

#[cfg(unix)]
#[test]
fn a_portable_plugin_does_not_load_hooks_through_a_link() {
    let f = Fixture::new();
    enable(&f);
    file(
        &f,
        "real/own.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"linked"}]}]}}"#,
    );
    let manifest = PORTABLE.replace(
        "EXTENSION",
        r#","extensions":{"com.openai":{"hooks":"./shared/own.json"}}"#,
    );
    file(&f, "plugin.json", &manifest);
    f.link(&f.path(&format!("{ROOT}/real")), &format!("{ROOT}/shared"));
    assert!(hook_commands(&f).is_empty());
    file(&f, "plugin.json", &manifest.replace("shared", "real"));
    assert_eq!(hook_commands(&f), ["linked"]);
}

#[test]
fn project_plugin_switches_control_all_components_using_the_same_config_layers() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!("[plugins.\"example@local\"]\nenabled = false\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n", f.path("work/repo").display()));
    f.home(
        "work/repo/.codex/config.toml",
        "[plugins.\"example@local\"]\nenabled = true\n",
    );
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    file(
        &f,
        "mcp.json",
        r#"{"mcpServers":{"plugin-server":{"command":"server"}}}"#,
    );
    file(
        &f,
        "skills/main/SKILL.md",
        "---\nname: plugin-skill\ndescription: Skill\n---\n# Skill\n",
    );
    file(
        &f,
        "hooks/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"plugin-hook"}]}]}}"#,
    );
    let first = scan(&f.roots);
    assert_eq!(plugin(&first).state, PluginState::Off);
    let setup = setup(&first);
    let project = &setup.projects[0];
    assert_eq!(project.plugin_switches.len(), 1);
    assert!(project.plugin_switches[0].on);
    let kinds = rules::effective_kinds(setup, project);
    for kind in [KindId::CodexMcp, KindId::CodexSkills, KindId::CodexHooks] {
        assert_eq!(
            kinds
                .iter()
                .find(|value| value.id == kind)
                .expect("kind")
                .items
                .len(),
            1
        );
    }
    let enabled = project
        .settings
        .as_ref()
        .expect("settings")
        .merged
        .iter()
        .find(|key| key.key == "plugins")
        .expect("plugins")
        .value
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some("enabled"))
        .expect("enabled");
    assert_eq!(enabled.text, "true");
    let file = first
        .report()
        .files
        .iter()
        .find(|file| file.id == enabled.written.as_ref().expect("source").file)
        .expect("file");
    assert!(file.path.ends_with("work/repo/.codex/config.toml"));
}

#[test]
fn a_broken_plugin_loses_its_diagnostic_when_local_becomes_active() {
    let f = Fixture::new();
    enable(&f);
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    file(&f, ".mcp.json", "{");
    let source_has_error = |snapshot: &Scan| {
        let files = &snapshot.report().files;
        rules::setup_diagnostics(snapshot.report(), &[])
            .iter()
            .flat_map(|s| &s.diagnostics)
            .any(|d| {
                files
                    .iter()
                    .any(|m| m.id == d.source.file && m.path.ends_with("/1.0.0/.mcp.json"))
            })
    };
    assert!(source_has_error(&scan(&f.roots)));
    f.home(
        ".codex/plugins/cache/local/example/local/.codex-plugin/plugin.json",
        r#"{"name":"example"}"#,
    );
    assert!(!source_has_error(&scan(&f.roots)));
}

#[test]
fn project_search_does_not_offer_commands_excluded_by_the_project_switch() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!("[plugins.\"example@local\"]\nenabled = true\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n", f.path("work/repo").display()));
    f.home(
        "work/repo/.codex/config.toml",
        "[plugins.\"example@local\"]\nenabled = false\n",
    );
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    file(
        &f,
        "skills/main/SKILL.md",
        "---\nname: scopedneedle\ndescription: Skill\n---\n",
    );
    let snapshot = scan(&f.roots);
    let setup = setup(&snapshot);
    let project = &setup.projects[0];
    let skill = &setup
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexSkills)
        .unwrap()
        .items[0]
        .id;
    let offers = |range| {
        let scope = search::SearchSelection { shown: &[], range };
        let groups = scope.rank(
            snapshot.report(),
            &search::read_query("scopedneedle"),
            &[],
            None,
            layerglass_core::model::Language::En,
            &|| false,
        );
        groups
            .iter()
            .flat_map(|g| &g.results)
            .any(|row| row.item.as_ref() == Some(skill))
    };
    assert!(offers(search::SearchRange::Local));
    assert!(!offers(search::SearchRange::Project(&project.id)));
}

#[test]
fn mixed_labels_without_a_unique_winner_do_not_invent_active_components() {
    let f = Fixture::new();
    enable(&f);
    // 10.0.0 > 2.0.0, 2.0.0 > 15-dev, 15-dev > 10.0.0.
    for version in ["2.0.0", "10.0.0", "15-dev"] {
        f.home(
            &format!(".codex/plugins/cache/local/example/{version}/.codex-plugin/plugin.json"),
            r#"{"name":"example"}"#,
        );
    }
    let snapshot = scan(&f.roots);
    let entry = plugin(&snapshot);
    assert_eq!(entry.state, PluginState::InstallationUnknown);
    assert!(entry.folder.is_none());
}

#[test]
fn only_registered_plugins_inherit_the_default() {
    for (config, expected) in [
        ("[plugins.'example@local']", PluginState::On),
        ("plugins._default.enabled=true", PluginState::NoSwitch),
        (
            "plugins._default.enabled=false\n[plugins.'example@local']",
            PluginState::Off,
        ),
        (
            "plugins._default.enabled=true\n[plugins.'example@local']",
            PluginState::On,
        ),
    ] {
        let f = Fixture::new();
        file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
        f.home(".codex/config.toml", config);
        assert_eq!(plugin(&scan(&f.roots)).state, expected, "{config}");
    }
}

#[test]
fn plugin_components_require_a_readable_manifest() {
    for (path, manifest) in [
        (".codex-plugin/plugin.json", None),
        (".codex-plugin/plugin.json", Some("{")),
        (".codex-plugin/plugin.json", Some(r#"{"keywords":[1]}"#)),
        ("plugin.json", Some(r#"{"name":"example"}"#)),
        (
            "plugin.json",
            Some(
                r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"BAD"}"#,
            ),
        ),
    ] {
        let f = Fixture::new();
        enable(&f);
        if let Some(raw) = manifest {
            file(&f, path, raw);
        }
        file(
            &f,
            "skills/test/SKILL.md",
            "---\nname: test\ndescription: Test\n---\nBody",
        );
        let s = scan(&f.roots);
        assert_eq!(plugin(&s).state, PluginState::Invalid, "{manifest:?}");
        assert!(
            !setup(&s)
                .kinds
                .iter()
                .flat_map(|k| &k.items)
                .any(|i| matches!(i.detail, Detail::Skill(_)))
        );
    }
}

#[test]
fn plugin_mcp_rejects_even_a_false_ema_auth() {
    let f = Fixture::new();
    f.home(".codex/config.toml","[plugins.'example@local']\nenabled=true\n[plugins.'example@local'.mcp_servers.docs]\nenabled=true\nema_auth=false");
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    file(
        &f,
        ".mcp.json",
        r#"{"mcpServers":{"docs":{"command":"fake"}}}"#,
    );
    let s = scan(&f.roots);
    let server = setup(&s)
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::McpServer(m) => Some(m),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        server.off,
        Some(layerglass_core::model::McpOff::PluginDisabled)
    );
}

#[test]
fn plugin_marketplace_must_match_the_admin_source() {
    let f = Fixture::new();
    enable(&f);
    file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
    f.system("etc/codex/requirements.toml", "[marketplaces]\nrestrict_to_allowed_sources=true\n[marketplaces.allowed_sources.a]\nsource='local'\npath='/demo/local'");
    assert_eq!(plugin(&scan(&f.roots)).state, PluginState::Restricted);
    for (source, allow, expected) in [
        (
            "source_type='git'\nsource='https://git.example.org/a.git'\nref='test'",
            "source='git'\nurl='https://git.example.org/a.git'\nref='main'",
            PluginState::ContextUnknown,
        ),
        (
            "source_type='git'\nsource='https://git.example.org/a.git'\nref='main'",
            "source='git'\nurl='https://git.example.org/a.git'\nref='main'",
            PluginState::On,
        ),
        ("", "", PluginState::Restricted),
        (
            "source_type='git'\nsource='https://git.example.org/a.git'",
            "source='git'\nurl='https://git.example.org/b.git'",
            PluginState::ContextUnknown,
        ),
        (
            "source_type='git'\nsource='https://git.example.org/a.git'",
            "source='git'\nurl='https://git.example.org/a.git'",
            PluginState::On,
        ),
        (
            "source_type='git'\nsource='git@git.example.org:a/b.git'",
            "source='host_pattern'\nhost_pattern='^git[.]example[.]org$'",
            PluginState::ContextUnknown,
        ),
        (
            "source_type='git'\nsource='https://bad.example.org/a.git'",
            "source='host_pattern'\nhost_pattern='^git[.]example[.]org$'",
            PluginState::ContextUnknown,
        ),
        (
            "source_type='local'\nsource='/demo/local'",
            "source='local'\npath='/demo/local'",
            PluginState::On,
        ),
        (
            "source_type='local'\nsource='/demo/local2'",
            "source='local'\npath='/demo/local'",
            PluginState::ContextUnknown,
        ),
    ] {
        let f = Fixture::new();
        let rules = if allow.is_empty() {
            String::new()
        } else {
            format!("[marketplaces.allowed_sources.a]\n{allow}")
        };
        f.system(
            "etc/codex/requirements.toml",
            &format!("[marketplaces]\nrestrict_to_allowed_sources=true\n{rules}"),
        );
        f.home(
            ".codex/config.toml",
            &format!("[plugins.'example@local']\nenabled=true\n[marketplaces.local]\n{source}"),
        );
        file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
        assert_eq!(plugin(&scan(&f.roots)).state, expected, "{source} {allow}");
    }
}

#[test]
fn legacy_plugin_skills_recurse_but_portable_skills_stop_at_one_level() {
    for portable in [false, true] {
        let f = Fixture::new();
        enable(&f);
        if portable {
            file(&f, "plugin.json", &PORTABLE.replace("EXTENSION", ""));
        } else {
            file(&f, ".codex-plugin/plugin.json", r#"{"name":"example"}"#);
        }
        for (dir, name) in [("nested", "deep"), (".private", "hidden")] {
            file(
                &f,
                &format!("skills/{dir}/test/SKILL.md"),
                &format!("---\nname: {name}\ndescription: Test\n---\nBody"),
            );
        }
        let s = scan(&f.roots);
        let skills: Vec<_> = setup(&s)
            .kinds
            .iter()
            .filter(|k| k.id == KindId::CodexSkills)
            .flat_map(|k| &k.items)
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(
            skills,
            if portable {
                vec![]
            } else {
                vec!["example:deep"]
            }
        );
    }
}

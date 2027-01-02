//! Tests installed plugins, including manifest locations and validation, requirements for enabling
//! plugins, and their skills, agents, commands, hooks, MCP servers, and system prompts.
use super::*;
use layerglass_core::{rules::effective_files, tool_name};

/// A manifest that uses every kind of content.
const KIT: &str = r#"{
  "name": "kit", "version": "1.2.0", "description": "Release helpers",
  "skills": "./skills", "commands": ["./commands", "./extra/ship.md"],
  "systemPrompt": "Prefer small releases.",
  "hooks": [{"event": "Stop", "command": "./hooks/stop.sh"}, {"event": "Later", "command": "x"}],
  "mcpServers": {
    "docs": {"url": "https://example.org/mcp"},
    "local": {"command": "./bin/server", "cwd": "./bin"},
    "off": {"command": "node", "enabled": false},
    "outside": {"command": "/usr/bin/env"}
  }
}"#;

/// A skill or agent named `name`.
fn named(name: &str) -> String {
    format!("---\nname: {name}\ndescription: Example.\n---\nBody\n")
}

/// A file that takes effect inside a plugin. `main` is the manifest that declares it.
fn from(main: &str) -> (&str, &str, Option<&str>) {
    ("Selected", "Declared here", Some(main))
}

/// Writes a plugin named `kit` with several kinds of content. `enabled` sets the switch in the
/// installation record.
fn kit(f: &Fixture, enabled: bool) {
    plugin(f, "kit", KIT);
    let write = |name: &str, text: &str| {
        f.home(&format!(".kimi-code/plugins/managed/kit/{name}"), text);
    };
    write("skills/lint/SKILL.md", &named("lint"));
    write("agents/reviewer.md", &named("reviewer"));
    write(
        "commands/git/tag.md",
        "---\ndescription: Tag it.\n---\nTag\n",
    );
    write("extra/ship.md", "Ship it\n");
    installed(f, &[("kit", enabled)]);
}

#[test]
fn an_enabled_plugin_lists_its_contents() {
    let f = Fixture::new();
    kit(&f, true);
    let c = personal(&f);
    let main = manifest("kit");
    let entry = fact(&c, &main, "kit");
    assert_eq!(result(&c, &main, "kit"), HERE);
    assert_eq!(entry.value.as_deref(), Some("1.2.0"));
    assert_eq!(entry.description.as_deref(), Some("Release helpers"));
    // Installation records and marketplace caches normally stay out of the plugin list because they
    // aren't plugins.
    assert_eq!(c.listed("Plugins"), [(main.as_str(), "kit")]);
    for (file, name) in [
        ("skills/lint/SKILL.md", "kit:lint"),
        ("agents/reviewer.md", "reviewer"),
        ("commands/git/tag.md", "kit:git/tag"),
        ("extra/ship.md", "kit:ship"),
    ] {
        let found = result(&c, &inside("kit", file), name);
        assert_eq!(found, from(&main), "{file}");
    }
    assert_eq!(result(&c, &main, "systemPrompt"), HERE);
    assert_eq!(result(&c, &main, "Stop"), HERE);
    assert_eq!(result(&c, &main, "Later"), WRONG);
    assert_eq!(result(&c, &main, "plugin-kit:docs"), HERE);
    assert_eq!(result(&c, &main, "plugin-kit:local"), HERE);
    assert_eq!(result(&c, &main, "plugin-kit:outside"), WRONG);
    let off = ("Disabled", "Declared here", None);
    assert_eq!(result(&c, &main, "plugin-kit:off"), off);
    // The line number points to the original server declaration in the manifest, before renaming.
    let docs = c.items.iter().find(|item| item.name == "plugin-kit:docs");
    assert_eq!(docs.unwrap().lines.map(|lines| lines.from), Some(7));
}

#[test]
fn the_project_page_keeps_the_installation_record_among_its_sources() {
    let f = Fixture::new();
    kit(&f, true);
    f.home("repo/AGENTS.md", "Rules\n");
    let c = project(&f);
    let report = c.scan.report();
    let tool = report.tools.iter().find(|t| tool_name(t.id) == "Kimi Code");
    let setup = &tool.unwrap().setups[0];
    let files = effective_files(setup, &setup.projects[0]);
    let record = c.files.iter().find(|m| m.path == INSTALLED).unwrap();
    let listed: Vec<_> = files.iter().filter(|s| s.file == record.id).collect();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].idle);
    assert!(c.entries(record).next().is_none());
}

#[test]
fn nothing_in_a_disabled_plugin_is_used() {
    let f = Fixture::new();
    kit(&f, false);
    f.home(".kimi-code/skills/lint/SKILL.md", &named("lint"));
    let c = personal(&f);
    let main = manifest("kit");
    assert_eq!(
        result(&c, &main, "kit"),
        ("Disabled", "Switched off", Some(INSTALLED))
    );
    let off = ("Disabled", "Switched off", Some(main.as_str()));
    for (file, name) in [
        ("skills/lint/SKILL.md", "kit:lint"),
        ("agents/reviewer.md", "reviewer"),
        ("extra/ship.md", "kit:ship"),
    ] {
        assert_eq!(result(&c, &inside("kit", file), name), off, "{file}");
    }
    for name in ["Stop", "plugin-kit:docs", "systemPrompt"] {
        let (state, reason, _) = result(&c, &main, name);
        assert_eq!((state, reason), ("Disabled", "Switched off"), "{name}");
    }
    assert_eq!(
        result(&c, "~/.kimi-code/skills/lint/SKILL.md", "lint"),
        HERE
    );
}

#[test]
fn a_record_without_a_readable_plugin_is_reported_on_the_list() {
    let f = Fixture::new();
    installed(&f, &[("gone", true), ("old", false)]);
    let c = personal(&f);
    assert_eq!(
        result(&c, INSTALLED, "gone"),
        ("Unconfirmed", "Incomplete source", None)
    );
    assert_eq!(result(&c, INSTALLED, "old").0, "Disabled");
    f.home(".kimi-code/plugins/installed.json", r#"{"version":1}"#);
    assert_eq!(result(&personal(&f), INSTALLED, "plugins"), WRONG);
    f.home(
        ".kimi-code/plugins/installed.json",
        r#"{"plugins":[{"root":"/x"}]}"#,
    );
    assert_eq!(result(&personal(&f), INSTALLED, "plugins"), WRONG);
    f.home(".kimi-code/plugins/installed.json", "{");
    let c = personal(&f);
    assert_eq!(
        result(&c, INSTALLED, "installed.json"),
        ("Invalid", "Malformed file", None)
    );
}

#[test]
fn a_copy_without_a_record_is_not_loaded() {
    let f = Fixture::new();
    kit(&f, true);
    plugin(&f, "left", r#"{"name":"left"}"#);
    let c = personal(&f);
    let unused = ("Disabled", "Not read", None);
    assert_eq!(result(&c, &manifest("left"), "left"), unused);
    assert_eq!(result(&c, &manifest("kit"), "kit"), HERE);
}

#[test]
fn a_plugin_may_live_elsewhere_in_the_home_folder() {
    let f = Fixture::new();
    f.home("work/kit/kimi.plugin.json", r#"{"name":"kit"}"#);
    f.home("work/kit/agents/reviewer.md", &named("reviewer"));
    let root = f.path("work/kit");
    let records = serde_json::json!({"plugins": [{"id": "kit", "root": root, "enabled": true}]});
    f.home(".kimi-code/plugins/installed.json", &records.to_string());
    let c = personal(&f);
    assert_eq!(result(&c, "~/work/kit/kimi.plugin.json", "kit"), HERE);
    let agent = "~/work/kit/agents/reviewer.md";
    assert_eq!(
        result(&c, agent, "reviewer"),
        from("~/work/kit/kimi.plugin.json")
    );
}

#[test]
fn the_first_manifest_is_used_and_mistakes_close_the_plugin() {
    let f = Fixture::new();
    kit(&f, true);
    f.home(
        ".kimi-code/plugins/managed/kit/.kimi-plugin/plugin.json",
        r#"{"name":"other"}"#,
    );
    let main = manifest("kit");
    let c = personal(&f);
    assert_eq!(
        result(&c, &inside("kit", ".kimi-plugin/plugin.json"), "kit"),
        (
            "Overridden",
            "Ignored compatibility file",
            Some(main.as_str())
        )
    );
    let agent = inside("kit", "agents/reviewer.md");
    let second = inside("kit", ".kimi-plugin/plugin.json");
    let wrong = ("Invalid", "Invalid declaration", Some(second.as_str()));
    for text in [
        r#"{"name":"not a name"}"#,
        r#"{"version":"1"}"#,
        r#"{"name":"kit","skills":"../outside"}"#,
        r#"{"name":"kit","skills":7}"#,
    ] {
        plugin(&f, "kit", text);
        let c = personal(&f);
        assert_eq!(result(&c, &main, "kit"), wrong, "{text}");
        assert_eq!(
            result(&c, &agent, "reviewer"),
            ("Disabled", "Invalid sibling", Some(main.as_str())),
            "{text}"
        );
    }
    plugin(&f, "kit", r#"{"name":"kit","apiVersion":2}"#);
    let c = personal(&f);
    assert_eq!(
        result(&c, &main, "kit"),
        ("Selected", "Declared here", Some(second.as_str()))
    );
}

#[test]
fn a_skill_folder_or_the_plugin_itself_can_be_a_skill() {
    let f = Fixture::new();
    kit(&f, true);
    f.home(
        ".kimi-code/plugins/managed/kit/skills/SKILL.md",
        &named("all"),
    );
    f.home(
        ".kimi-code/plugins/managed/solo/SKILL.md",
        &named("solo:run"),
    );
    plugin(&f, "solo", r#"{"name":"solo"}"#);
    installed(&f, &[("kit", true), ("solo", true)]);
    let c = personal(&f);
    assert_eq!(
        result(&c, &inside("kit", "skills/SKILL.md"), "kit:all"),
        from(&manifest("kit"))
    );
    assert_eq!(
        result(&c, &inside("kit", "skills/lint/SKILL.md"), "kit:lint"),
        from(&manifest("kit"))
    );
    // Avoid adding the plugin ID twice if it's already present.
    assert_eq!(
        result(&c, &inside("solo", "SKILL.md"), "solo:run"),
        from(&manifest("solo"))
    );
}

#[test]
fn a_skill_folder_inside_another_does_not_hide_its_neighbors() {
    let f = Fixture::new();
    plugin(
        &f,
        "kit",
        r#"{"name":"kit","skills":["./skills/team","./skills"]}"#,
    );
    for name in ["team/lint", "review"] {
        let last = name.rsplit('/').next().unwrap();
        f.home(
            &format!(".kimi-code/plugins/managed/kit/skills/{name}/SKILL.md"),
            &named(last),
        );
    }
    installed(&f, &[("kit", true)]);
    let c = personal(&f);
    for (path, name) in [("team/lint", "kit:lint"), ("review", "kit:review")] {
        let path = inside("kit", &format!("skills/{path}/SKILL.md"));
        assert_eq!(result(&c, &path, name), from(&manifest("kit")));
        // Register each file only once.
        assert_eq!(c.files.iter().filter(|file| file.path == path).count(), 1);
    }
}

#[test]
fn a_skill_switch_accepts_both_names_and_agents_yield_to_personal_ones() {
    let f = Fixture::new();
    kit(&f, true);
    f.home(".kimi-code/agents/reviewer.md", &named("reviewer"));
    for name in ["lint", "kit:lint"] {
        f.home(
            ".kimi-code/config.toml",
            &format!("[[skills.config]]\nname = \"{name}\"\nenabled = false\n"),
        );
        let c = personal(&f);
        assert_eq!(
            result(&c, &inside("kit", "skills/lint/SKILL.md"), "kit:lint"),
            ("Disabled", "Switched off", Some(CONFIG)),
            "{name}"
        );
        assert_eq!(
            result(&c, &inside("kit", "agents/reviewer.md"), "reviewer"),
            (
                "Overridden",
                "Higher priority",
                Some("~/.kimi-code/agents/reviewer.md")
            )
        );
    }
}

#[test]
fn ui_permissions_are_not_part_of_the_release_manifest() {
    let f = Fixture::new();
    kit(&f, true);
    let main = manifest("kit");
    f.home(
        ".kimi-code/plugins/ui-governance.json",
        r#"{"plugins":{"kit":{"localProcessTrusted":false}}}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, &main, "Stop"), HERE);
    assert_eq!(result(&c, &main, "plugin-kit:local"), HERE);
    assert!(
        !c.files
            .iter()
            .any(|file| file.path.ends_with("ui-governance.json"))
    );
}

#[test]
fn availability_uses_the_registry_or_a_unique_matching_artifact() {
    let f = Fixture::new();
    kit(&f, true);
    let main = manifest("kit");
    let file = "~/.kimi-code/plugins/availability.json";
    let cache = serde_json::json!({"version":1,"sources":{
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad":{
            "kit":{"checkedAt":"now","platforms":["cloud"],"artifactSource":"first"}
        },
        "other":{"kit":{"checkedAt":"now","clients":["desktop"],"artifactSource":"second"}}
    }});
    f.home(".kimi-code/plugins/availability.json", &cache.to_string());
    let blocked = ("Disabled", "Not read", Some(file));
    let uncertain = ("Unconfirmed", "Entry point required", Some(file));
    for (origin, registry, artifact, expected) in [
        ("marketplace", Some(" abc "), "second", blocked),
        ("marketplace", Some("other"), "second", uncertain),
        ("marketplace", None, "missing", blocked),
        ("marketplace", Some("missing"), "first", HERE),
        ("unknown", None, "first", blocked),
        ("unknown", None, "missing", HERE),
        ("unknown", Some("abc"), "second", HERE),
        ("custom", Some("abc"), "first", HERE),
    ] {
        let record = serde_json::json!({"plugins":[{"id":"kit","root":f.path(".kimi-code/plugins/managed/kit"),
          "enabled":true,"origin":origin,"marketplaceSource":registry,"originalSource":artifact,"catalogId":"kit"}]});
        f.home(".kimi-code/plugins/installed.json", &record.to_string());
        let c = personal(&f);
        assert_eq!(result(&c, &main, "kit"), expected, "{record}");
        assert_eq!(result(&c, &main, "Stop").0, expected.0);
    }
}

#[test]
fn servers_follow_the_users_switch_and_the_settings_files() {
    let f = Fixture::new();
    kit(&f, true);
    let main = manifest("kit");
    let record = serde_json::json!({"plugins": [{
        "id": "kit",
        "root": f.path(".kimi-code/plugins/managed/kit"),
        "enabled": true,
        "capabilities": {"mcpServers": {"docs": {"enabled": false}, "off": {"enabled": true}}},
    }]});
    f.home(".kimi-code/plugins/installed.json", &record.to_string());
    let c = personal(&f);
    assert_eq!(
        result(&c, &main, "plugin-kit:docs"),
        ("Disabled", "Switched off", Some(INSTALLED))
    );
    assert_eq!(result(&c, &main, "plugin-kit:off"), HERE);
    // The personal file uses a plugin server's full name to change its settings.
    let servers = "~/.kimi-code/mcp.json";
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"plugin-kit:local":{"enabled":false}}}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, servers, "plugin-kit:local").0, "Disabled");
    assert_eq!(
        result(&c, &main, "plugin-kit:local"),
        ("Overridden", "Inherited connection", Some(servers))
    );
    // An invalid file also prevents plugin servers loaded alongside it from taking effect.
    f.home(".kimi-code/mcp.json", "{");
    assert_eq!(
        result(&personal(&f), &main, "plugin-kit:local"),
        ("Disabled", "Invalid sibling", Some(servers))
    );
}

#[test]
fn a_custom_system_prompt_must_ask_for_plugin_instructions() {
    let f = Fixture::new();
    plugin(
        &f,
        "kit",
        r#"{"name":"kit","systemPrompt":"a","systemPromptPath":"./prompt.md"}"#,
    );
    f.home(".kimi-code/plugins/managed/kit/prompt.md", "Be brief.");
    installed(&f, &[("kit", true)]);
    let main = manifest("kit");
    let file = inside("kit", "prompt.md");
    let system = "~/.kimi-code/SYSTEM.md";
    f.home(".kimi-code/SYSTEM.md", "Mine.");
    let c = personal(&f);
    let replaced = ("Overridden", "Higher priority", Some(system));
    assert_eq!(
        result(&c, system, "SYSTEM.md"),
        ("Selected", "Declared here", Some(main.as_str()))
    );
    assert_eq!(result(&c, &main, "systemPrompt"), replaced);
    assert_eq!(result(&c, &file, "prompt.md"), replaced);
    f.home(".kimi-code/SYSTEM.md", "Mine.\n${plugin_sections}\n");
    let c = personal(&f);
    assert_eq!(result(&c, &main, "systemPrompt"), HERE);
    assert_eq!(result(&c, &file, "prompt.md"), from(&main));
    // Ignore content that exceeds the size limit.
    let long = "a".repeat(32 * 1024 + 1);
    f.home(".kimi-code/plugins/managed/kit/prompt.md", &long);
    assert_eq!(
        result(&personal(&f), &file, "prompt.md"),
        ("Disabled", "Too large", Some(main.as_str()))
    );
}

#[test]
fn installation_without_enabled_stays_off() {
    let f = Fixture::new();
    kit(&f, true);
    let records = serde_json::json!({"plugins":[{"id":"kit","root":f.path(".kimi-code/plugins/managed/kit")}]});
    f.home(&INSTALLED[2..], &records.to_string());
    let c = personal(&f);
    for name in ["kit", "Stop"] {
        assert_eq!(fact(&c, &manifest("kit"), name).state, State::Disabled);
    }
    assert_eq!(
        fact(&c, &inside("kit", "extra/ship.md"), "kit:ship").state,
        State::Disabled
    );
}

#[test]
fn last_readable_installation_controls_each_plugin() {
    let f = Fixture::new();
    kit(&f, true);
    let root = f.path(".kimi-code/plugins/managed/kit");
    for enabled in [false, true] {
        let records = serde_json::json!({"plugins":[{"id":"kit","root":root,"enabled":!enabled},{"id":"kit","root":root,"enabled":enabled},{"id":"kit","root":f.path("missing"),"enabled":!enabled}]});
        f.home(&INSTALLED[2..], &records.to_string());
        let c = personal(&f);
        for name in ["kit", "Stop"] {
            assert_eq!(
                fact(&c, &manifest("kit"), name).state,
                if enabled {
                    State::Selected
                } else {
                    State::Disabled
                }
            );
        }
    }
}

#[test]
fn only_the_first_plugin_command_with_a_given_name_is_callable() {
    let f = Fixture::new();
    kit(&f, true);
    for file in ["b", "a"] {
        f.home(
            &inside("kit", &format!("commands/{file}.md"))[2..],
            "---\nname: echo\n---\nBody",
        );
    }
    let c = personal(&f);
    let first = inside("kit", "commands/a.md");
    let first_command = fact(&c, &first, "kit:echo");
    assert_eq!(first_command.state, State::Selected);
    assert_eq!(
        first_command
            .invocation
            .as_ref()
            .unwrap()
            .command
            .as_deref(),
        Some("/kit:echo")
    );
    assert!(
        fact(&c, &inside("kit", "commands/b.md"), "kit:echo")
            .invocation
            .is_none()
    );
    assert_eq!(
        result(&c, &inside("kit", "commands/b.md"), "kit:echo"),
        ("Overridden", "Higher priority", Some(first.as_str()))
    );
}

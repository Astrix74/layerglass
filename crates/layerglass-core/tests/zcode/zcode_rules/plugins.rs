//! Tests plugin sources, enabled states, manifest validation, and the skills, commands, subagents,
//! hooks, and MCP servers inside plugins.
use super::*;

/// Installation records.
const INSTALLED: &str = "~/.zcode/cli/plugins/installed_plugins.json";
/// The manifest for bundled plugins.
const BUNDLED: &str =
    "~/.zcode/cli/plugins/marketplaces/zcode-plugins-official/bundled-marketplace.json";
/// The marketplace for bundled plugins.
const OFFICIAL: &str = "zcode-plugins-official";
/// Personal configuration that enables plugin `kit@team`.
const ON: &str = r#"{"plugins":{"enabledPlugins":{"kit@team":true}}}"#;
/// The cache directory for one version, relative to the home folder.
fn cache(market: &str, name: &str, version: &str) -> String {
    format!(".zcode/cli/plugins/cache/{market}/{name}/{version}")
}

/// The path to a file in plugin `kit` as shown in the report.
fn kit(name: &str) -> String {
    format!("~/{}/{name}", cache("team", "kit", "1.0.0"))
}

/// The path to the `kit` manifest as shown in the report.
fn main() -> String {
    kit(".zcode-plugin/plugin.json")
}

/// Writes records for plugins installed from the marketplace.
fn installed(f: &Fixture, plugins: &[(&str, &str, &str)]) {
    let records: Vec<_> = plugins
        .iter()
        .map(|(market, name, version)| {
            serde_json::json!({
                "id": format!("{name}@{market}"), "name": name, "marketplace": market,
                "version": version, "installPath": f.path(&cache(market, name, version)),
                "installedAt": "2026-12-01T00:00:00Z", "scope": "user"
            })
        })
        .collect();
    let text = serde_json::json!({ "version": 1, "plugins": records });
    f.home(&INSTALLED[2..], &text.to_string());
}

/// Writes records for plugins bundled with ZCode. `path` is the cache directory.
fn bundled(f: &Fixture, plugins: &[(&str, &str)]) {
    let entries: Vec<_> = plugins
        .iter()
        .map(|(name, path)| serde_json::json!({ "name": name, "cachePath": f.path(path) }))
        .collect();
    let text = serde_json::json!({
        "version": 1, "manifest": { "name": OFFICIAL, "plugins": entries }
    });
    f.home(&BUNDLED[2..], &text.to_string());
}

/// Installs plugin `kit` using `manifest` for its manifest and `files` for its files.
fn install_kit(f: &Fixture, config: &str, manifest: &str, files: &[(&str, &str)]) {
    f.home(".zcode/cli/config.json", config);
    installed(f, &[("team", "kit", "1.0.0")]);
    f.home(&main()[2..], manifest);
    for (name, text) in files {
        f.home(&kit(name)[2..], text);
    }
}

/// Content declared by `source` that takes effect as usual.
fn from(source: &str) -> (&str, &str, Option<&str>) {
    ("Selected", "Declared here", Some(source))
}

/// Names of items belonging to `kit` within a given kind.
fn names<'a>(c: &'a Reported, category: &str) -> Vec<&'a str> {
    c.listed(category)
        .into_iter()
        .filter(|(path, _)| path.starts_with(&kit("")))
        .map(|(_, name)| name)
        .collect()
}

#[test]
fn an_enabled_plugin_lists_its_contents() {
    let f = Fixture::new();
    let manifest = r#"{
  "name": "kit", "version": "1.0.0", "description": "Release helpers",
  "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "true"}]}]},
  "mcpServers": {"local": {"command": "${ZCODE_PLUGIN_ROOT}/bin/server"}}
}"#;
    install_kit(
        &f,
        ON,
        manifest,
        &[
            ("skills/lint/SKILL.md", &named("lint")),
            ("commands/git/Tag.md", "Tag the release"),
            ("agents/reviewer.md", &named("reviewer")),
            ("agents/deep/other.md", &named("other")),
            ("agents/notes.markdown", &named("notes")),
            (
                "hooks/hooks.json",
                &format!(r#"{{"hooks":{{"Stop":{HOOK}}}}}"#),
            ),
            (
                ".mcp.json",
                r#"{"mcpServers":{"docs":{"url":"https://example.org/mcp"}}}"#,
            ),
        ],
    );
    let c = personal(&f);
    let main = main();
    let entry = fact(&c, &main, "kit");
    assert_eq!(entry.value.as_deref(), Some("1.0.0"));
    assert_eq!(entry.description.as_deref(), Some("Release helpers"));
    assert_eq!(result(&c, &main, "kit"), from(INSTALLED));
    assert_eq!(c.listed("Settings").len(), 1);
    // Keep installation records out of the plugin list. They aren't plugins.
    assert_eq!(c.listed("Plugins"), [(main.as_str(), "kit")]);
    for (file, name) in [
        ("skills/lint/SKILL.md", "kit:lint"),
        ("commands/git/Tag.md", "git:tag"),
        ("agents/reviewer.md", "kit:reviewer"),
        ("hooks/hooks.json", "Stop"),
        (".mcp.json", "plugin:kit:docs"),
    ] {
        assert_eq!(result(&c, &kit(file), name), from(&main), "{file}");
    }
    assert_eq!(names(&c, "Agents"), ["kit:reviewer"]);
    assert_eq!(result(&c, &main, "PreToolUse"), from(INSTALLED));
    assert_eq!(result(&c, &main, "plugin:kit:local"), from(INSTALLED));
}

#[test]
fn a_plugin_follows_its_switches() {
    let main = main();
    // Each case pairs personal and project configuration with the expected result for the plugin
    // and its skill.
    for (personal, project_config, expected) in [
        ("{}", "{}", ("Disabled", "Switched off", Some(INSTALLED))),
        (
            r#"{"plugins":{"enabledPlugins":{"kit@other":true}}}"#,
            "{}",
            ("Disabled", "Switched off", Some(INSTALLED)),
        ),
        (ON, "{}", from(INSTALLED)),
        (
            ON,
            r#"{"plugins":{"enabledPlugins":{"kit@team":false}}}"#,
            ("Disabled", "Switched off", Some(PROJECT)),
        ),
        ("{}", ON, from(INSTALLED)),
        (
            r#"{"plugins":{"enabled":false,"enabledPlugins":{"kit@team":true}}}"#,
            "{}",
            ("Disabled", "Switched off", Some(CONFIG)),
        ),
        // Project configuration can't disable all plugins.
        (ON, r#"{"plugins":{"enabled":false}}"#, from(INSTALLED)),
    ] {
        let f = Fixture::new();
        let skill = named("lint");
        install_kit(
            &f,
            personal,
            r#"{"name":"kit"}"#,
            &[("skills/lint/SKILL.md", &skill)],
        );
        f.home("repo/.zcode/config.json", project_config);
        let c = project(&f);
        assert_eq!(
            result(&c, &main, "kit"),
            expected,
            "{personal} {project_config}"
        );
        let inside = result(&c, &kit("skills/lint/SKILL.md"), "kit:lint");
        assert_eq!(inside, (expected.0, expected.1, Some(main.as_str())));
    }
}

#[test]
#[allow(clippy::disallowed_methods)]
fn an_unreadable_configuration_leaves_plugins_open() {
    let f = Fixture::new();
    install_kit(&f, "{}", r#"{"name":"kit"}"#, &[("commands/a.md", "Run")]);
    // Skip files with a second hard link.
    std::fs::hard_link(f.path(&CONFIG[2..]), f.path("copy.json")).unwrap();
    let c = personal(&f);
    let main = main();
    assert_eq!(
        result(&c, &main, "kit"),
        ("Unconfirmed", "Incomplete source", Some(CONFIG))
    );
    assert_eq!(
        result(&c, &kit("commands/a.md"), "a"),
        ("Unconfirmed", "Incomplete source", Some(main.as_str()))
    );
}

#[test]
fn bundled_plugins_use_the_listed_version() {
    let f = Fixture::new();
    let (old, new) = (
        cache(OFFICIAL, "pdf", "1.0.0"),
        cache(OFFICIAL, "pdf", "0.9.0"),
    );
    let design = cache(OFFICIAL, "design", "1.0.0");
    let elsewhere = cache("team", "docs", "1.0.0");
    for (dir, name) in [
        (&old, "pdf"),
        (&new, "pdf"),
        (&design, "design"),
        (&elsewhere, "docs"),
    ] {
        f.home(
            &format!("{dir}/.zcode-plugin/plugin.json"),
            &format!(r#"{{"name":"{name}"}}"#),
        );
    }
    bundled(
        &f,
        &[("pdf", &new), ("design", &design), ("docs", &elsewhere)],
    );
    let c = personal(&f);
    let path = |dir: &str| format!("~/{dir}/.zcode-plugin/plugin.json");
    // Some bundled plugins are enabled by default.
    assert_eq!(result(&c, &path(&new), "pdf"), from(BUNDLED));
    assert_eq!(
        result(&c, &path(&design), "design"),
        ("Disabled", "Switched off", Some(BUNDLED))
    );
    // Skip older versions and directories pointing elsewhere.
    let plugins: Vec<_> = c
        .listed("Plugins")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(plugins, ["pdf", "design"]);
}

#[test]
fn a_removed_bundled_plugin_gives_way_to_the_installed_copy() {
    let f = Fixture::new();
    let (own, copy) = (
        cache(OFFICIAL, "pdf", "1.0.0"),
        cache(OFFICIAL, "pdf", "2.0.0"),
    );
    for dir in [&own, &copy] {
        f.home(
            &format!("{dir}/.zcode-plugin/plugin.json"),
            r#"{"name":"pdf"}"#,
        );
    }
    bundled(&f, &[("pdf", &own)]);
    installed(&f, &[(OFFICIAL, "pdf", "2.0.0")]);
    let path = |dir: &str| format!("~/{dir}/.zcode-plugin/plugin.json");
    let c = personal(&f);
    assert_eq!(result(&c, &path(&own), "pdf"), from(BUNDLED));
    assert_eq!(
        result(&c, &path(&copy), "pdf"),
        ("Overridden", "Higher priority", Some(path(&own).as_str()))
    );
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"suppressedBuiltins":["pdf@zcode-plugins-official"]}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, &path(&own), "pdf"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    assert_eq!(result(&c, &path(&copy), "pdf"), from(INSTALLED));
}

#[test]
fn folders_in_the_personal_configuration_are_enabled_at_once() {
    let f = Fixture::new();
    let own = f.path("tools/kit");
    let config = serde_json::json!({ "plugins": { "dirs": [own] } });
    f.home(".zcode/cli/config.json", &config.to_string());
    f.home("tools/kit/.zcode-plugin/plugin.json", r#"{"name":"kit"}"#);
    f.home("tools/kit/skills/lint/SKILL.md", &named("lint"));
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, c.listed("Plugins")[0].1), HERE);
    let main = "~/tools/kit/.zcode-plugin/plugin.json";
    assert_eq!(result(&c, main, "kit"), from(CONFIG));
    assert_eq!(
        result(&c, "~/tools/kit/skills/lint/SKILL.md", "kit:lint"),
        from(main)
    );

    // Pair each path as written with its expected status in the configuration.
    for (dir, expected) in [
        ("~/tools/kit", ("Disabled", "Not read", None)),
        ("tools/kit", ("Unconfirmed", "Entry point required", None)),
        ("/opt/kit", ("Unconfirmed", "Outside scope", None)),
    ] {
        let config = serde_json::json!({ "plugins": { "dirs": [dir] } });
        f.home(".zcode/cli/config.json", &config.to_string());
        let c = personal(&f);
        assert_eq!(
            result(&c, CONFIG, c.listed("Plugins")[0].1),
            expected,
            "{dir}"
        );
        assert_eq!(c.listed("Plugins").len(), 1, "{dir}");
    }
}

#[test]
fn only_the_first_manifest_is_used() {
    let f = Fixture::new();
    let other = kit(".claude-plugin/plugin.json");
    install_kit(&f, ON, r#"{"name":"kit"}"#, &[]);
    f.home(&other[2..], r#"{"name":"claude-kit"}"#);
    let main = main();
    let c = personal(&f);
    assert_eq!(
        result(&c, &other, "kit"),
        (
            "Overridden",
            "Ignored compatibility file",
            Some(main.as_str())
        )
    );
    // Even if the first manifest is invalid, skip the rest and load none of the plugin's contents.
    for (text, key) in [
        (r#"{"name":"Kit"}"#, "1.0.0"),
        (
            r#"{"name":"kit","userConfig":{"token":{"type":"secret"}}}"#,
            "kit",
        ),
    ] {
        f.home(&main[2..], text);
        f.home(&kit("commands/a.md")[2..], "Run");
        let c = personal(&f);
        assert_eq!(
            result(&c, &main, key),
            ("Invalid", "Invalid declaration", Some(INSTALLED)),
            "{text}"
        );
        assert_eq!(
            result(&c, &kit("commands/a.md"), "a"),
            ("Disabled", "Invalid sibling", Some(main.as_str()))
        );
    }
}

#[test]
fn a_missing_plugin_is_noted_in_the_record() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json", ON);
    installed(&f, &[("team", "kit", "1.0.0"), ("team", "old", "1.0.0")]);
    let c = personal(&f);
    assert_eq!(
        result(&c, INSTALLED, "kit"),
        ("Unconfirmed", "Incomplete source", None)
    );
    assert_eq!(
        result(&c, INSTALLED, "old"),
        ("Disabled", "Switched off", None)
    );
}

#[test]
fn the_manifest_can_place_components_elsewhere() {
    let f = Fixture::new();
    let manifest = r#"{
  "name": "kit",
  "skills": ["./pack/one", "pack", "../outside"],
  "commands": "./more",
  "agents": ["team"]
}"#;
    let text = named("x");
    install_kit(
        &f,
        ON,
        manifest,
        &[
            ("pack/one/SKILL.md", &named("one")),
            // If the directory is itself a skill, ignore nested skills.
            ("pack/one/two/SKILL.md", &named("two")),
            ("pack/three/SKILL.md", &named("three")),
            ("skills/unused/SKILL.md", &text),
            ("commands/a.md", "A"),
            ("more/b.md", "B"),
            ("agents/c.md", &named("c")),
            ("team/d.md", &named("d")),
        ],
    );
    let c = personal(&f);
    // Specifying `skills` skips the default directory. List overlapping directories only once.
    assert_eq!(names(&c, "Skills"), ["skills", "kit:one", "kit:three"]);
    assert_eq!(names(&c, "Commands"), ["a", "b"]);
    assert_eq!(names(&c, "Agents"), ["kit:c", "kit:d"]);
    assert_eq!(
        result(&c, &main(), "skills"),
        ("Invalid", "Invalid declaration", Some(INSTALLED))
    );
}

#[test]
fn links_inside_a_plugin_are_not_followed() {
    let f = Fixture::new();
    install_kit(&f, ON, r#"{"name":"kit"}"#, &[]);
    let skill = f.home("shared/lint/SKILL.md", &named("lint"));
    let agent = f.home("shared/reviewer.md", &named("reviewer"));
    let folder = &kit("")[2..];
    f.link(skill.parent().unwrap(), &format!("{folder}skills/lint"));
    f.link(&skill, &format!("{folder}skills/own/SKILL.md"));
    f.link(&agent, &format!("{folder}agents/reviewer.md"));
    let c = personal(&f);
    assert!(names(&c, "Skills").is_empty());
    assert_eq!(
        result(&c, &kit("agents/reviewer.md"), "reviewer.md").1,
        "Link not loaded"
    );
}

#[test]
fn personal_commands_come_before_plugin_commands() {
    let f = Fixture::new();
    let manifest = r#"{"name":"kit","commands":{
  "tag": {"content": "Tag", "description": "Tag it"},
  "ship": {"content": "Ship"},
  "both": {"content": "A", "source": "b.md"},
  "gone": {"source": "gone.md"}
}}"#;
    install_kit(
        &f,
        ON,
        manifest,
        &[
            ("commands/ship.md", "Ship"),
            ("commands/plan.md", "Plan"),
            ("skills/lint/SKILL.md", &named("lint")),
        ],
    );
    f.home(".zcode/commands/plan.md", "Plan");
    f.home(".zcode/skills/lint/SKILL.md", &named("lint"));
    let c = personal(&f);
    let main = main();
    let own = "~/.zcode/commands/plan.md";
    assert_eq!(
        result(&c, &kit("commands/plan.md"), "plan"),
        ("Overridden", "Higher priority", Some(own))
    );
    // Plugin skills include the plugin name, so they don't conflict with personal skills of the
    // same name.
    assert_eq!(result(&c, "~/.zcode/skills/lint/SKILL.md", "lint"), HERE);
    assert_eq!(
        result(&c, &kit("skills/lint/SKILL.md"), "kit:lint"),
        from(&main)
    );
    // ZCode checks the plugin's command directory before commands declared in its manifest.
    assert_eq!(
        fact(&c, &main, "tag").description.as_deref(),
        Some("Tag it")
    );
    assert_eq!(result(&c, &main, "tag"), from(INSTALLED));
    assert_eq!(
        result(&c, &main, "ship"),
        (
            "Overridden",
            "Higher priority",
            Some(kit("commands/ship.md").as_str())
        )
    );
    for name in ["both", "gone"] {
        assert_eq!(result(&c, &main, name).0, "Invalid", "{name}");
    }
}

#[test]
fn records_and_empty_hook_files_are_sources_not_entries() {
    let f = Fixture::new();
    install_kit(
        &f,
        ON,
        r#"{"name":"kit"}"#,
        &[("hooks/hooks.json", r#"{"hooks":{}}"#)],
    );
    let c = personal(&f);
    for file in [INSTALLED, &kit("hooks/hooks.json")] {
        assert!(c.files.iter().any(|meta| meta.path == file), "{file}");
        assert!(
            c.items
                .iter()
                .all(|item| c.files.iter().all(|m| m.id != item.file || m.path != file)),
            "{file}"
        );
    }
    f.home(&kit("hooks/hooks.json")[2..], "{");
    let c = personal(&f);
    assert_eq!(
        result(&c, &kit("hooks/hooks.json"), "hooks.json").0,
        "Invalid"
    );
}

#[test]
fn plugin_hooks_turn_on_personal_hooks() {
    let hooks = format!(
        r#"{{"hooks":{{"Stop":{HOOK},"SubagentStop":{HOOK},"PreToolUse":[{{"hooks":[]}}]}}}}"#
    );
    let own = |plugins: &str| {
        format!(r#"{{"plugins":{plugins},"hooks":{{"events":{{"Stop":{HOOK}}}}}}}"#)
    };
    let f = Fixture::new();
    install_kit(
        &f,
        &own(r#"{"enabledPlugins":{"kit@team":true}}"#),
        r#"{"name":"kit","hooks":"./hooks/hooks.json"}"#,
        &[("hooks/hooks.json", &hooks)],
    );
    let project_hooks = format!(r#"{{"hooks":{{"events":{{"Stop":{HOOK}}}}}}}"#);
    f.home("repo/.zcode/config.json", &project_hooks);
    let c = project(&f);
    let (main, file) = (main(), kit("hooks/hooks.json"));
    assert_eq!(result(&c, &file, "Stop"), from(&main));
    assert_eq!(result(&c, &file, "SubagentStop").1, "Not read");
    assert_eq!(result(&c, &file, "PreToolUse").1, "Invalid declaration");
    // The manifest lists the default file again. Read it only once.
    assert_eq!(names(&c, "Hooks").len(), 3);
    // With no global switch in the personal configuration, personal hooks run alongside the
    // plugin's hooks. Project hooks are unaffected.
    assert_eq!(result(&c, CONFIG, "Stop"), from(&main));
    assert_eq!(
        result(&c, PROJECT, "Stop"),
        ("Disabled", "Switched off", None)
    );

    f.home(".zcode/cli/config.json", &own("{}"));
    let c = project(&f);
    assert_eq!(
        result(&c, CONFIG, "Stop"),
        ("Disabled", "Switched off", None)
    );
    assert_eq!(
        result(&c, &file, "Stop"),
        ("Disabled", "Switched off", Some(main.as_str()))
    );
}

#[test]
fn later_plugin_servers_replace_earlier_ones() {
    let f = Fixture::new();
    let manifest = r#"{"name":"kit","mcpServers":[
  "./servers.json", "./.mcp.json", {"docs":{"command":"node"},"off":{"command":"node","enabled":false}}
]}"#;
    let config = r#"{"plugins":{"enabledPlugins":{"kit@team":true}},
  "mcp":{"servers":{"plugin:kit:mine":{"command":"own"}}}}"#;
    install_kit(
        &f,
        config,
        manifest,
        &[
            (
                ".mcp.json",
                r#"{"docs":{"command":"a"},"mine":{"command":"a"}}"#,
            ),
            (
                "servers.json",
                r#"{"mcpServers":{"docs":{"command":"b"},"bad":{"type":"ws","url":"x"},"text":"x"}}"#,
            ),
        ],
    );
    let c = personal(&f);
    let main = main();
    let first = kit(".mcp.json");
    let second = kit("servers.json");
    let replaced = ("Overridden", "Higher priority", Some(main.as_str()));
    assert_eq!(result(&c, &first, "plugin:kit:docs"), replaced);
    assert_eq!(result(&c, &second, "plugin:kit:docs"), replaced);
    assert_eq!(result(&c, &main, "plugin:kit:docs"), from(INSTALLED));
    assert_eq!(result(&c, &main, "plugin:kit:off").0, "Disabled");
    for name in ["plugin:kit:bad", "plugin:kit:text"] {
        assert_eq!(result(&c, &second, name).0, "Invalid", "{name}");
    }
    // Configuration can override a plugin server by declaring the same fully qualified name.
    assert_eq!(
        result(&c, &first, "plugin:kit:mine"),
        ("Overridden", "Higher priority", Some(CONFIG))
    );
}

#[test]
fn servers_wait_for_the_values_they_need() {
    let f = Fixture::new();
    let manifest = r#"{
  "name": "kit",
  "userConfig": {
    "device": {"type": "string"}, "port": {"type": "number", "default": 80},
    "region": {"type": "string"}, "token": {"type": "string", "sensitive": true}
  },
  "mcpServers": {
    "ready": {"command": "node", "args": ["${user_config.port}", "${user_config.region}", "${HOME}"]},
    "option": {"command": "node", "args": ["${user_config.device}"], "env": {"A": "${KEY}"}},
    "secret": {"url": "https://example.org", "headers": {"X": "${user_config.token}"}},
    "key": {"command": "node", "env": {"A": "${KEY}"}},
    "shown": {"command": "node", "args": ["${user_config.token}"]},
    "session": {"command": "node", "args": ["${CLAUDE_SESSION_ID}"]}
  }
}"#;
    let config = r#"{"plugins":{"enabledPlugins":{"kit@team":true},"options":{"kit@team":{"region":"eu"}}}}"#;
    install_kit(&f, config, manifest, &[]);
    let c = personal(&f);
    let main = main();
    for (name, state, reason) in [
        ("ready", "Selected", "Declared here"),
        ("option", "Disabled", "Option required"),
        ("secret", "Unconfirmed", "Runtime required"),
        ("key", "Unconfirmed", "Runtime required"),
        ("shown", "Invalid", "Invalid declaration"),
        ("session", "Invalid", "Invalid declaration"),
    ] {
        let found = result(&c, &main, &format!("plugin:kit:{name}"));
        assert_eq!((found.0, found.1), (state, reason), "{name}");
    }
}

#[test]
fn closing_a_whole_kind_covers_plugins() {
    let f = Fixture::new();
    let config = r#"{"features":{"skill":false,"subagent":false,"mcp":false},
  "plugins":{"enabledPlugins":{"kit@team":true}}}"#;
    install_kit(
        &f,
        config,
        r#"{"name":"kit"}"#,
        &[
            ("skills/a/SKILL.md", &named("a")),
            ("agents/b.md", &named("b")),
            (".mcp.json", r#"{"c":{"command":"node"}}"#),
        ],
    );
    let c = personal(&f);
    let off = ("Disabled", "Switched off", Some(CONFIG));
    assert_eq!(result(&c, &kit("skills/a/SKILL.md"), "kit:a"), off);
    assert_eq!(result(&c, &kit("agents/b.md"), "kit:b"), off);
    assert_eq!(result(&c, &kit(".mcp.json"), "plugin:kit:c"), off);
}

#[test]
fn plugins_move_with_the_storage_folder() {
    let f = Fixture::new();
    installed(&f, &[("team", "kit", "1.0.0")]);
    let config = serde_json::json!({ "storage": { "dir": f.path("state") } });
    f.home(".zcode/cli/config.json", &config.to_string());
    let folder = "state/cli/plugins/cache/team/docs/1.0.0";
    f.home(
        &format!("{folder}/.codex-plugin/plugin.json"),
        r#"{"name":"docs"}"#,
    );
    // Installation records can also be an object keyed by plugin ID.
    let records = serde_json::json!({
        "plugins": { "docs@team": [{ "installPath": f.path(folder) }] }
    });
    f.home(
        "state/cli/plugins/installed_plugins.json",
        &records.to_string(),
    );
    let c = personal(&f);
    let names: Vec<_> = c
        .listed("Plugins")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(names, ["docs"]);
}

#[test]
fn generated_commands_respect_their_file_switch() {
    let f = Fixture::new();
    let path = f.path(".zcode/cli/plugins/data/kit@team/generated-commands/manual.md");
    let config = serde_json::json!({"plugins":{"enabledPlugins":{"kit@team":true}},"command":{(path.to_str().unwrap()):{"enable":false}}});
    install_kit(
        &f,
        &config.to_string(),
        r#"{"name":"kit","commands":{"manual":{"content":"Hello"}}}"#,
        &[],
    );
    assert_eq!(
        result(&personal(&f), &main(), "manual"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
}

#[test]
fn generated_commands_need_a_description_or_text() {
    let f = Fixture::new();
    install_kit(
        &f,
        ON,
        r#"{"name":"kit","commands":{
        "blank":{"content":"   "},"stub":{"source":"empty.md"},"valid":{"source":"note.md"},
        "named":{"content":"   ","description":"Header"}
    }}"#,
        &[("empty.md", ""), ("note.md", "Run this")],
    );
    let c = personal(&f);
    for name in ["blank", "stub"] {
        assert_eq!(fact(&c, &main(), name).state, State::Invalid, "{name}");
    }
    for name in ["valid", "named"] {
        assert_eq!(fact(&c, &main(), name).state, State::Selected, "{name}");
    }
}

#[test]
fn marketplace_ids_require_both_parts() {
    for id in ["@team", "kit@"] {
        let f = Fixture::new();
        install_kit(
            &f,
            ON,
            r#"{"name":"kit"}"#,
            &[("commands/report.md", "Report")],
        );
        let entries = serde_json::json!({"plugins":{(id):{"installPath":f.path(&cache("team","kit","1.0.0"))}}});
        f.home(&INSTALLED[2..], &entries.to_string());
        assert!(!personal(&f).files.iter().any(|file| file.path == main()));
    }
}

#[test]
fn backup_installations_depend_on_open_transactions() {
    for (primary, transaction, expected) in [
        (false, false, State::Selected),
        (false, true, State::Unconfirmed),
        (true, true, State::Unconfirmed),
    ] {
        let f = Fixture::new();
        f.home(&CONFIG[2..], ON);
        f.home(&main()[2..], r#"{"name":"kit"}"#);
        f.home(&kit("commands/report.md")[2..], "Report");
        let entries = serde_json::json!({"plugins":{"kit@team":{"installPath":f.path(&cache("team","kit","1.0.0"))}}});
        f.home(
            ".zcode/cli/plugins/.installed_plugins.json.backup",
            &entries.to_string(),
        );
        if primary {
            f.home(&INSTALLED[2..], &entries.to_string());
        }
        if transaction {
            f.home(
                ".zcode/cli/plugins/.installed_plugins.json.transaction.json",
                "{}",
            );
        }
        let c = personal(&f);
        assert_eq!(fact(&c, &main(), "kit").state, expected);
        assert_eq!(
            fact(&c, &kit("commands/report.md"), "report").state,
            expected
        );
    }
}

#[test]
fn mistaken_records_are_reported_and_the_others_still_load() {
    let f = Fixture::new();
    f.home(&CONFIG[2..], ON);
    f.home(&main()[2..], r#"{"name":"kit"}"#);
    let good = serde_json::json!({"installPath": f.path(&cache("team", "kit", "1.0.0"))});
    let wrong = ("Invalid", "Invalid declaration", None);
    for (records, name) in [
        (serde_json::json!({"plugins": "kit"}), "plugins"),
        (serde_json::json!({"plugins": [{"name": "half"}]}), "half"),
        (serde_json::json!({"plugins": [3]}), "plugins"),
        (
            serde_json::json!({"plugins": {"kit@team": good, "half@team": {}}}),
            "half@team",
        ),
        (
            serde_json::json!({"plugins": {"kit@team": [good, {}]}}),
            "kit@team",
        ),
    ] {
        f.home(&INSTALLED[2..], &records.to_string());
        let c = personal(&f);
        assert_eq!(result(&c, INSTALLED, name), wrong, "{records}");
        if records["plugins"].is_object() {
            assert_eq!(fact(&c, &main(), "kit").state, State::Selected);
        }
    }
    f.home(&INSTALLED[2..], r#"{"version":1}"#);
    assert_eq!(personal(&f).listed("Plugins"), []);
}

#[test]
fn an_unusable_bundled_list_is_reported() {
    for (text, name) in [
        (r#"{"version":2,"manifest":{"plugins":[]}}"#, "version"),
        (r#"{"manifest":{"plugins":[]}}"#, "version"),
        (r#"{"version":1,"manifest":[]}"#, "manifest"),
        (r#"{"version":1,"manifest":{"plugins":false}}"#, "plugins"),
        (r#"{"version":1,"manifest":{"plugins":[{}]}}"#, "plugins"),
    ] {
        let f = Fixture::new();
        f.home(&BUNDLED[2..], text);
        let c = personal(&f);
        let wrong = ("Invalid", "Invalid declaration", None);
        assert_eq!(result(&c, BUNDLED, name), wrong, "{text}");
    }
}

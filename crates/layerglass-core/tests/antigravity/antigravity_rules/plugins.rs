//! Plugin switches and plugin contents.
use super::*;

/// The directory for personal plugins.
const DIR: &str = ".gemini/config/plugins";

/// The file that holds user switches.
const STATE: &str = "~/.gemini/config/config.json";

/// Creates a plugin with several kinds of content and returns the manifest path.
fn plugin(f: &Fixture, dir: &str, manifest: &str) -> String {
    f.home(&format!("{dir}/skills/lint/SKILL.md"), &named("lint"));
    f.home(&format!("{dir}/agents/audit.md"), &named("audit"));
    f.home(&format!("{dir}/rules/AGENTS.md"), "rules");
    f.home(
        &format!("{dir}/hooks.json"),
        r#"{"check":{"Stop":[{"command":"check"}]}}"#,
    );
    f.home(
        &format!("{dir}/mcp_config.json"),
        r#"{"mcpServers":{"docs":{"command":"docs"}}}"#,
    );
    f.home(&format!("{dir}/plugin.json"), manifest);
    format!("~/{dir}/plugin.json")
}

/// Files and names of the plugin's contents.
const CONTENTS: [(&str, &str); 5] = [
    ("skills/lint/SKILL.md", "kit:lint"),
    ("agents/audit.md", "audit"),
    ("rules/AGENTS.md", "AGENTS.md"),
    ("hooks.json", "check"),
    ("mcp_config.json", "kit_docs"),
];

#[test]
fn an_enabled_plugin_loads_its_contents_under_its_name() {
    let f = Fixture::new();
    let path = plugin(
        &f,
        &format!("{DIR}/folder"),
        "{\"name\":\"kit\",\"version\":\"1.2.0\", // comment\n\"description\":\"Tools\",}",
    );
    let c = personal(&f);
    assert_eq!(result(&c, &path, "kit"), HERE);
    let kit = fact(&c, &path, "kit");
    assert_eq!(kit.value.as_deref(), Some("1.2.0"));
    assert_eq!(kit.description.as_deref(), Some("Tools"));
    for (file, name) in CONTENTS {
        assert_eq!(
            result(&c, &format!("~/{DIR}/folder/{file}"), name),
            ("Selected", "Declared here", Some(path.as_str())),
            "{file}"
        );
    }
}

#[test]
fn a_disabled_plugin_disables_everything_in_it() {
    let f = Fixture::new();
    let path = plugin(&f, &format!("{DIR}/folder"), r#"{"name":"kit"}"#);
    // Look up the switch by directory name. The name in the manifest doesn't matter.
    f.home(
        ".gemini/config/config.json",
        r#"{"plugins":{"folder":{"enabled":false},"kit":{"enabled":true}},"other":{}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, &path, "kit"),
        ("Disabled", "Switched off", Some(STATE))
    );
    for (file, name) in CONTENTS {
        assert_eq!(
            result(&c, &format!("~/{DIR}/folder/{file}"), name),
            ("Disabled", "Switched off", Some(path.as_str())),
            "{file}"
        );
    }
    assert_eq!(
        state(&c, STATE, "other"),
        ("Declared", "Loading not checked")
    );
}

#[test]
fn the_user_switch_wins_over_the_manifest() {
    let f = Fixture::new();
    let path = plugin(&f, &format!("{DIR}/kit"), r#"{"disabled":true}"#);
    let c = personal(&f);
    // Use the directory name if the manifest omits the name.
    assert_eq!(
        result(&c, &path, "kit"),
        ("Disabled", "Declared here", None)
    );
    f.home(
        ".gemini/config/config.json",
        r#"{"plugins":{"kit":{"enabled":true}}}"#,
    );
    assert_eq!(result(&personal(&f), &path, "kit"), HERE);
    // The state is unconfirmed if the switch can't be read.
    f.home(".gemini/config/config.json", "{");
    assert_eq!(
        result(&personal(&f), &path, "kit"),
        ("Unconfirmed", "Incomplete source", Some(STATE))
    );
}

#[test]
fn a_plugin_that_asks_for_variables_starts_disabled() {
    let f = Fixture::new();
    let path = plugin(&f, &format!("{DIR}/kit"), r#"{"name":"kit"}"#);
    f.home(
        &format!("{DIR}/kit/mcp_config.json"),
        r#"{"mcpServers":{"docs":{"url":"https://example.org","variables":[{"name":"TOKEN"}]}}}"#,
    );
    assert_eq!(
        state(&personal(&f), &path, "kit"),
        ("Disabled", "Switched off")
    );
    f.home(
        ".gemini/config/config.json",
        r#"{"plugins":{"kit":{"enabled":true}}}"#,
    );
    assert_eq!(result(&personal(&f), &path, "kit"), HERE);
}

#[test]
fn the_dedicated_manifest_is_read_first() {
    let f = Fixture::new();
    let root = plugin(&f, &format!("{DIR}/kit"), r#"{"name":"root"}"#);
    f.home(
        &format!("{DIR}/kit/.antigravity-plugin/plugin.json"),
        r#"{"name":"kit"}"#,
    );
    f.home(
        &format!("{DIR}/kit/.claude-plugin/plugin.json"),
        r#"{"name":"claude"}"#,
    );
    let c = personal(&f);
    let own = format!("~/{DIR}/kit/.antigravity-plugin/plugin.json");
    assert_eq!(state(&c, &own, "kit"), ("Selected", "Declared here"));
    assert_eq!(
        result(&c, &root, "kit"),
        (
            "Overridden",
            "Ignored compatibility file",
            Some(own.as_str())
        )
    );
    let skill = format!("~/{DIR}/kit/skills/lint/SKILL.md");
    assert_eq!(fact(&c, &skill, "kit:lint").state.key(), "Selected");
    assert!(!paths(&c).iter().any(|path| path.contains(".claude-plugin")));
}

#[test]
fn project_plugins_wait_for_trust_and_same_names_stay_open() {
    let f = Fixture::new();
    let own = plugin(&f, "repo/.agents/plugins/kit", r#"{"name":"kit"}"#);
    let c = opened(&f, "repo");
    assert_eq!(state(&c, &own, "kit"), ("Unconfirmed", "Trust required"));
    let skill = "~/repo/.agents/plugins/kit/skills/lint/SKILL.md";
    assert_eq!(
        result(&c, skill, "kit:lint"),
        ("Unconfirmed", "Trust required", Some(own.as_str()))
    );
    assert_eq!(result(&trusted(&f, "repo"), &own, "kit"), HERE);
    let shared = plugin(&f, &format!("{DIR}/other"), r#"{"name":"kit"}"#);
    let c = trusted(&f, "repo");
    for (path, other) in [(&own, &shared), (&shared, &own)] {
        assert_eq!(
            result(&c, path, "kit"),
            ("Unconfirmed", "Runtime required", Some(other.as_str()))
        );
    }
}

#[test]
fn skill_roots_are_added_once_relative_to_the_plugin_not_its_manifest() {
    let f = Fixture::new();
    let dir = format!("{DIR}/kit");
    let manifest = format!("{dir}/.antigravity-plugin/plugin.json");
    f.home(
        &manifest,
        r#"{"name":"kit","skills":["./extra","extra/","./skills/","tools/more"]}"#,
    );
    for (folder, name) in [
        ("skills", "first"),
        ("extra", "second"),
        ("tools/more", "third"),
    ] {
        f.home(&format!("{dir}/{folder}/{name}/SKILL.md"), &named(name));
    }
    let c = personal(&f);
    let parent = format!("~/{manifest}");
    for (folder, name) in [
        ("skills", "first"),
        ("extra", "second"),
        ("tools/more", "third"),
    ] {
        let path = format!("~/{dir}/{folder}/{name}/SKILL.md");
        assert_eq!(
            result(&c, &path, &format!("kit:{name}")),
            ("Selected", "Declared here", Some(parent.as_str()))
        );
        assert_eq!(paths(&c).iter().filter(|p| **p == path).count(), 1);
    }
    f.home(
        &manifest,
        r#"{"name":"kit","skills":"./extra","disabled":true}"#,
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, &format!("~/{dir}/extra/second/SKILL.md"), "kit:second"),
        ("Disabled", "Switched off", Some(parent.as_str()))
    );
    assert!(!paths(&c).iter().any(|p| p.ends_with("third/SKILL.md")));
}

#[test]
fn extra_skills_cannot_escape_the_plugin_or_extend_a_portable_manifest() {
    let f = Fixture::new();
    let dir = format!("{DIR}/kit");
    let outside = f.home(&format!("{DIR}/elsewhere/x/SKILL.md"), &named("outside"));
    f.link(
        outside.parent().unwrap().parent().unwrap(),
        &format!("{dir}/redirect"),
    );
    f.link(outside.parent().unwrap(), &format!("{dir}/extra/alias"));
    f.link(&outside, &format!("{dir}/extra/link/SKILL.md"));
    f.home(&format!("{dir}/extra/local/SKILL.md"), &named("local"));
    f.home(&format!("{dir}/skills/main/SKILL.md"), &named("main"));
    let manifest = format!("{dir}/plugin.json");
    f.home(&manifest,&serde_json::json!({
        "name":"kit","skills":["../elsewhere","redirect","extra",outside.parent().unwrap().parent().unwrap(),42]
    }).to_string());
    let c = personal(&f);
    assert!(c.items.iter().any(|item| item.name == "kit:local"));
    assert!(!c.items.iter().any(|item| item.name.contains("outside")));
    assert!(
        !paths(&c)
            .iter()
            .any(|p| p.contains("elsewhere") || p.contains("redirect/"))
    );
    f.home(&manifest,r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"kit","skills":"extra"}"#);
    let c = personal(&f);
    assert!(c.items.iter().any(|item| item.name == "kit:main"));
    assert!(!paths(&c).iter().any(|p| p.contains("/extra/")));
}

#[test]
fn portable_mcp_overlay_switches_only_declared_servers() {
    let f = Fixture::new();
    let root = format!("{DIR}/kit");
    f.home(&format!("{root}/plugin.json"),r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"kit","version":"1.0.0","description":"Demo"}"#);
    f.home(&format!("{root}/mcp.json"),r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json","mcpServers":{"docs":{"type":"streamable-http","url":"https://example.invalid/mcp"},"other":{"type":"stdio","command":"other"}}}"#);
    let overlay = format!("{root}/com.google.antigravity/mcp_config.json");
    f.home(&overlay,r#"{"mcpServers":{"docs":{"disabled":true},"other":{"disabled":false,"url":"https://example.invalid"},"ghost":{"command":"ignored"}}}"#);
    let c = personal(&f);
    let path = format!("~/{root}/mcp.json");
    assert_eq!(
        result(&c, &path, "kit_docs"),
        (
            "Disabled",
            "Switched off",
            Some(format!("~/{overlay}").as_str())
        )
    );
    assert_eq!(result(&c, &path, "kit_other").0, "Selected");
    assert!(!c.items.iter().any(|item| item.name.contains("ghost")));
}

#[test]
fn unsupported_plugin_versions_do_not_load_even_when_enabled() {
    let f = Fixture::new();
    let root = format!("{DIR}/kit");
    f.home(&STATE[2..], r#"{"plugins":{"kit":{"enabled":true}}}"#);
    f.home(&format!("{root}/skills/lint/SKILL.md"), &named("lint"));
    for (version, expected) in [
        ("9.0.0", "Invalid"),
        ("1.0.0", "Selected"),
        ("1.1.0", "Selected"),
    ] {
        f.home(&format!("{root}/plugin.json"),&format!(r#"{{"$schema":"https://agent-plugins.org/schemas/{version}/plugin.schema.json","name":"kit","version":"1.0.0","description":"Demo"}}"#));
        let c = personal(&f);
        assert_eq!(
            result(&c, &format!("~/{root}/plugin.json"), "kit").0,
            expected
        );
        let selected = c
            .items
            .iter()
            .any(|item| item.name == "kit:lint" && declaration(item).state.key() == "Selected");
        assert_eq!(selected, expected == "Selected");
    }
}

#[test]
fn both_dedicated_manifests_use_the_plugin_root() {
    for folder in [".gemini-plugin", ".antigravity-plugin"] {
        let f = Fixture::new();
        let root = format!("{DIR}/kit");
        let path = format!("{root}/{folder}/plugin.json");
        f.home(&path, r#"{"name":"kit"}"#);
        f.home(&format!("{root}/skills/lint/SKILL.md"), &named("lint"));
        f.home(
            &format!("{root}/mcp_config.json"),
            r#"{"mcpServers":{"docs":{"command":"docs","variables":[{"name":"DEMO"}]}}}"#,
        );
        let c = personal(&f);
        assert_eq!(result(&c, &format!("~/{path}"), "kit").0, "Disabled");
        assert_eq!(
            result(&c, &format!("~/{root}/skills/lint/SKILL.md"), "kit:lint").0,
            "Disabled"
        );
        assert_eq!(
            result(&c, &format!("~/{root}/mcp_config.json"), "kit_docs").0,
            "Disabled"
        );
    }
}

#[test]
fn unsupported_portable_child_versions_reject_the_plugin() {
    for kind in ["mcp", "hooks"] {
        let f = Fixture::new();
        let root = format!("{DIR}/kit");
        f.home(&format!("{root}/plugin.json"), r#"{"$schema":"https://agent-plugins.org/schemas/1.1.0/plugin.schema.json","name":"kit","version":"1.0.0","description":"Demo"}"#);
        f.home(&format!("{root}/skills/lint/SKILL.md"), &named("lint"));
        f.home(
            &format!("{root}/{kind}.json"),
            &format!(
                r#"{{"$schema":"https://agent-plugins.org/schemas/9.0.0/{kind}.schema.json"}}"#
            ),
        );
        let c = personal(&f);
        assert_eq!(
            result(&c, &format!("~/{root}/plugin.json"), "kit").0,
            "Invalid"
        );
        assert!(
            !c.items
                .iter()
                .any(|item| item.name == "kit:lint" && declaration(item).state.key() == "Selected")
        );
        for (version, expected) in [("1.0.0", "Invalid"), ("1.1.0", "Selected")] {
            f.home(
                &format!("{root}/{kind}.json"),
                &format!(r#"{{"$schema":"https://agent-plugins.org/schemas/{version}/{kind}.schema.json"}}"#),
            );
            let c = personal(&f);
            assert_eq!(
                result(&c, &format!("~/{root}/plugin.json"), "kit").0,
                expected
            );
        }
    }
}

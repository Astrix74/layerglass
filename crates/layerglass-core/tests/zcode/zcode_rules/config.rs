//! Tests acceptance or rejection of entire configuration files, the settings list, plugins,
//! providers, and hooks.
use super::*;

#[test]
fn one_mismatch_makes_the_command_line_client_ignore_the_whole_file() {
    // Pair each invalid input with the key the interface identifies.
    for (text, key) in [
        (r#"{"features":{"skill":"no"}}"#, "features.skill"),
        (r#"{"ui":{"theme":null}}"#, "ui.theme"),
        (r#"{"permission":{"mode":"ask"}}"#, "permission.mode"),
        (r#"{"storage":{"dir":""}}"#, "storage.dir"),
        (
            r#"{"toolConcurrency":{"maxConcurrency":0}}"#,
            "toolConcurrency.maxConcurrency",
        ),
        (r#"{"mcp":[]}"#, "mcp"),
        (r#"{"skills":{"notes":true}}"#, "skills.notes"),
        (r#"{"hooks":{"SessionStart":[]}}"#, "hooks.SessionStart"),
        (
            r#"{"hooks":{"events":{"SubagentStop":[]}}}"#,
            "hooks.events.SubagentStop",
        ),
        (
            r#"{"hooks":{"events":{"Stop":[{"hooks":[]}]}}}"#,
            "hooks.events.Stop",
        ),
        (
            r#"{"plugins":{"extraKnownMarketplaces":{"team":{"source":{"source":"github"}}}}}"#,
            "plugins.extraKnownMarketplaces.team",
        ),
    ] {
        let f = Fixture::new();
        // The switch in the same file that would otherwise disable skills no longer takes effect.
        let mut config: serde_json::Value = serde_json::from_str(text).unwrap();
        if config.get("skills").is_none() {
            config["skills"] = serde_json::json!({"enabled": false});
        }
        f.home(".zcode/cli/config.json", &config.to_string());
        f.home(".zcode/skills/a/SKILL.md", &named("a"));
        let c = personal(&f);
        assert_eq!(
            result(&c, CONFIG, key),
            ("Invalid", "Invalid declaration", None),
            "{text}"
        );
        assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), HERE);
    }
}

#[test]
fn values_the_format_accepts_do_not_reject_the_file() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{
  "unknown": {"any": [1]},
  "mcp": {"servers": []},
  "hooks": {"enabled": true, "events": {"Stop": [{"matcher": "", "hooks": [
    {"type": "process", "command": "x", "extra": 1}
  ]}]}},
  "plugins": {"options": {"a@b": {"n": 1, "s": "x", "on": true}},
    "extraKnownMarketplaces": {"m": {"source": {"source": "npm", "package": "x"}}}},
  "modelAnomalyGuard": {"toolCallWarningThreshold": 2.0},
  "ui": {"theme": "dark"}
}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "ui.theme"), HERE);
    assert_eq!(setting(&c, CONFIG, "ui.theme").value.text, "dark");
    assert_eq!(result(&c, CONFIG, "Stop"), HERE);
}

#[test]
fn a_syntax_error_is_a_final_result() {
    let f = Fixture::new();
    // Comments aren't allowed.
    f.home(".zcode/cli/config.json", "{ // note\n}");
    f.home(".zcode/skills/a/SKILL.md", &named("a"));
    let c = personal(&f);
    assert_eq!(
        result(&c, CONFIG, "config.json"),
        ("Invalid", "Malformed file", None)
    );
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), HERE);
}

#[test]
#[allow(clippy::disallowed_methods)]
fn an_unreadable_configuration_leaves_dependent_results_open() {
    let f = Fixture::new();
    // Skip files with a second hard link.
    let config = f.home(".zcode/cli/config.json", "{}");
    std::fs::hard_link(config, f.path("copy.json")).unwrap();
    f.home(".zcode/skills/a/SKILL.md", &named("a"));
    f.home(".zcode/agents/b.md", &named("b"));
    let c = personal(&f);
    let open = ("Unconfirmed", "Incomplete source", Some(CONFIG));
    assert_eq!(result(&c, "~/.zcode/skills/a/SKILL.md", "a"), open);
    assert_eq!(result(&c, "~/.zcode/agents/b.md", "b"), open);
}

#[test]
fn settings_show_public_values_and_unused_keys() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{
  "model": "old", "provider": {"x": {"apiKey": "secret-value"}},
  "permission": {"mode": "plan", "allowedTools": ["Bash"]},
  "network": {"httpProxy": "http://user:pass@proxy", "timeout": 30},
  "features": {"mcp": true}
}"#,
    );
    f.home(
        "repo/.zcode/config.json",
        r#"{"permission":{"mode":"broken"},"skills":{"enabled":false},"plugins":{"dirs":["tools"],"options":{}}}"#,
    );
    let c = project(&f);
    let value = |name| &setting(&c, CONFIG, name).value;
    assert_eq!(value("permission.mode").text, "plan");
    assert_eq!(value("network.timeout").text, "30");
    assert_eq!(value("features.mcp").text, "true");
    assert_eq!(value("permission.allowedTools").count, 1);
    assert!(!value("network.httpProxy").text.contains("user:pass"));
    let unused = ("Disabled", "Not read", None);
    for key in ["model", "provider.x"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Unconfirmed", "Runtime required", None)
        );
    }
    // These keys are removed from project configuration before validation, so errors in them don't
    // affect the rest of the file.
    for key in ["permission.mode", "skills.enabled", "plugins.options"] {
        assert_eq!(result(&c, PROJECT, key), unused);
    }
    assert_eq!(
        result(&c, PROJECT, "tools"),
        ("Unconfirmed", "Trust required", None)
    );
}

#[test]
fn switches_without_a_plugin_merge_by_plugin() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"enabledPlugins":{"review":true,"docs":false}}}"#,
    );
    f.home(
        "repo/.zcode/config.json",
        r#"{"plugins":{"enabledPlugins":{"review":false}}}"#,
    );
    let c = project(&f);
    assert_eq!(
        result(&c, CONFIG, "plugins.enabledPlugins.review"),
        ("Overridden", "Higher priority", Some(PROJECT))
    );
    assert_eq!(result(&c, CONFIG, "plugins.enabledPlugins.docs"), HERE);
    assert_eq!(
        result(&c, PROJECT, "plugins.enabledPlugins.review"),
        ("Selected", "Higher priority", Some(CONFIG))
    );
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"enabled":false,"enabledPlugins":{"review":true}}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, CONFIG, "plugins.enabledPlugins.review"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
}

#[test]
fn custom_providers_are_listed_without_their_keys() {
    let f = Fixture::new();
    f.home(
        ".zcode/v2/provider_config.json",
        r#"{"schemaVersion":1,"config":{"modelConfigRules":{"providerModelRules":[],"manualProviderModelRules":[]},"providerConfigRules":{"providerRules":[
  {"providerId":"team","config":{"access":{"type":"api-key","apiKey":"fixture-private-key"}}},
  {"providerId":"old","enabled":false,"config":{}}
]},"defaultModelSelection":{"providerId":"team","modelId":"m"}}}"#,
    );
    let c = personal(&f);
    let path = "~/.zcode/v2/provider_config.json";
    assert_eq!(result(&c, path, "team"), HERE);
    assert_eq!(result(&c, path, "old"), ("Disabled", "Declared here", None));
    let key = "config.defaultModelSelection";
    assert_eq!(setting(&c, path, key).doc_key.as_deref(), Some(key));
    assert_eq!(setting(&c, path, key).value.count, 2);
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    let text = c.scan.read_file(&file.id).unwrap().text;
    assert!(text.contains("providerId") && !text.contains("fixture-private-key"));
}

#[test]
fn hooks_need_a_switch_and_project_hooks_need_trust() {
    let config = |enabled: &str| format!(r#"{{"hooks":{{{enabled}"events":{{"Stop":{HOOK}}}}}}}"#);
    let on = r#""enabled":true,"#;
    let off = r#""enabled":false,"#;
    let closed = ("Disabled", "Switched off", None);
    let trust = ("Unconfirmed", "Trust required", None);
    let asks = ("Unconfirmed", "Trust required", Some(PROJECT));
    for (user, repo, user_result, repo_result) in [
        ("", "", closed, closed),
        (on, "", HERE, trust),
        // A project can disable its own hooks without affecting personal hooks.
        (on, off, HERE, ("Disabled", "Switched off", Some(PROJECT))),
        (off, on, ("Disabled", "Switched off", Some(CONFIG)), trust),
        ("", on, asks, trust),
    ] {
        let f = Fixture::new();
        f.home(".zcode/cli/config.json", &config(user));
        f.home("repo/.zcode/config.json", &config(repo));
        let c = project(&f);
        assert_eq!(result(&c, CONFIG, "Stop"), user_result, "{user} {repo}");
        assert_eq!(result(&c, PROJECT, "Stop"), repo_result, "{user} {repo}");
    }
}

#[test]
fn standalone_hook_files_are_not_sources() {
    let f = Fixture::new();
    f.home(".zcode/hooks.json", "{}");
    f.home(".agents/hooks.json", "{}");
    f.home(
        ".zcode/cli/config.json",
        r#"{"hooks":{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"command","command":"x","enabled":false}]}]}}}"#,
    );
    let c = personal(&f);
    assert_eq!(c.files.len(), 1);
    assert_eq!(
        result(&c, CONFIG, "Stop"),
        ("Disabled", "Declared here", None)
    );
    assert_eq!(setting(&c, CONFIG, "hooks.enabled").value.text, "true");
}

#[test]
fn disabled_categories_also_disable_their_configured_directories() {
    let f = Fixture::new();
    f.home("repo/kit/.zcode-plugin/plugin.json", r#"{"name":"kit"}"#);
    f.home("repo/shared/a/SKILL.md", &named("a"));
    for switches in [
        r#""skills":{"enabled":false,"roots":["./shared"]}"#,
        r#""features":{"skill":false},"skills":{"roots":["./shared"]}"#,
    ] {
        f.home(
            ".zcode/cli/config.json",
            &format!(r#"{{{switches},"plugins":{{"enabled":false,"dirs":["./kit"]}}}}"#),
        );
        let c = project(&f);
        for key in ["./shared", "./kit"] {
            assert_eq!(
                result(&c, CONFIG, key),
                ("Disabled", "Switched off", Some(CONFIG))
            );
        }
    }
}

#[test]
fn new_plugin_ids_supersede_both_old_switches_and_old_options() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{
        "enabledPlugins":{
         "computer-use@zcode-plugins-official":true,
         "zcode-cua@zcode-plugins-official":false},
        "options":{
         "zcode-cua@zcode-plugins-official":{"flag":true},
         "computer-use@zcode-plugins-official":{"flag":false}}}}"#,
    );
    let c = personal(&f);
    for section in ["enabledPlugins", "options"] {
        let current = format!("plugins.{section}.computer-use@zcode-plugins-official");
        let old = format!("plugins.{section}.zcode-cua@zcode-plugins-official");
        assert_eq!(
            result(&c, CONFIG, &current),
            ("Selected", "Higher priority", Some(CONFIG))
        );
        assert_eq!(
            result(&c, CONFIG, &old),
            ("Overridden", "Higher priority", Some(CONFIG))
        );
    }
}

use super::*;

const PATH: &str = "~/.gemini/antigravity-cli/settings.json";
const INVALID: (&str, &str, Option<&str>) = ("Invalid", "Invalid declaration", None);
const SIBLING: (&str, &str, Option<&str>) = ("Disabled", "Invalid sibling", None);
const OFF: (&str, &str, Option<&str>) = ("Disabled", "Switched off", Some(PATH));

#[test]
fn each_wrong_field_resets_just_its_top_level_setting() {
    let f = Fixture::new();
    f.home(
        SETTINGS,
        r#"{
        "gcp":{"project":"demo","location":"no"},
        "statusLine":{"enabled":false,"command":7,"padding":-1},
        "orchestrator":{"planner":false,"executor":"ok"},
        "permissions":{"allow":[1],"ask":["command(date)"],"deny":"no"},
        "voice":{"volume":101,"fullDuplex":"bad","voiceMode":"auto"},
        "title":true, "usageIndicators":["context","context"],"verbosity":"low"
    }"#,
    );
    let c = personal(&f);
    for key in [
        "gcp.location",
        "statusLine.command",
        "statusLine.padding",
        "orchestrator.planner",
        "permissions.allow",
        "permissions.deny",
        "voice.volume",
        "voice.fullDuplex",
        "usageIndicators",
    ] {
        assert_eq!(result(&c, PATH, key), INVALID, "{key}");
    }
    for key in [
        "gcp.project",
        "statusLine.enabled",
        "orchestrator.executor",
        "permissions.ask",
        "voice.voiceMode",
    ] {
        assert_eq!(result(&c, PATH, key), SIBLING, "{key}");
    }
    assert_eq!(result(&c, PATH, "verbosity"), HERE);
    assert_eq!(result(&c, PATH, "title"), HERE);
}

#[test]
fn unparseable_permission_strings_do_not_discard_other_rules() {
    let f = Fixture::new();
    f.home(SETTINGS,r#"{"permissions":{"allow":["bad","command(ls)"],"ask":["oops"],"deny":["write_file(.env)"]}}"#);
    let c = personal(&f);
    assert_eq!(result(&c, PATH, "permissions.allow"), HERE);
    assert_eq!(result(&c, PATH, "permissions.ask"), INVALID);
    assert_eq!(result(&c, PATH, "permissions.deny"), HERE);
}

#[test]
fn scripts_and_modes_control_their_dependent_settings() {
    let f = Fixture::new();
    f.home(
        SETTINGS,
        r#"{
        "title":{"enabled":false,"command":"title"},
        "terminalTitle":[], "statusLine":{"enabled":false,"command":"status","padding":3},
        "editorMode":"default","vimInsertFirst":true,
        "altScreenMode":"never","copyOnSelect":true,
        "colorScheme":"light","darkColorScheme":"dark","lightColorScheme":"light"
    }"#,
    );
    let c = personal(&f);
    for key in [
        "title.command",
        "statusLine.command",
        "statusLine.padding",
        "vimInsertFirst",
        "copyOnSelect",
        "darkColorScheme",
        "lightColorScheme",
    ] {
        assert_eq!(result(&c, PATH, key), OFF, "{key}");
    }
    assert_eq!(
        result(&c, PATH, "terminalTitle"),
        ("Overridden", "Higher priority", Some(PATH))
    );
    for key in [
        "title.enabled",
        "statusLine.enabled",
        "editorMode",
        "altScreenMode",
        "colorScheme",
    ] {
        assert_eq!(result(&c, PATH, key), HERE, "{key}");
    }
    f.home(SETTINGS,r#"{"title":{"command":"x"},"editorMode":"vim","vimInsertFirst":true,"colorScheme":"adaptive","lightColorScheme":"light","altScreenMode":"always","clearScrollbackOnResize":true}"#);
    let c = personal(&f);
    for key in ["title.command", "vimInsertFirst", "lightColorScheme"] {
        assert_eq!(result(&c, PATH, key), HERE, "{key}");
    }
    assert_eq!(result(&c, PATH, "clearScrollbackOnResize"), OFF);
}

#[test]
fn keys_missing_from_the_published_format_are_judged_like_the_cli() {
    let f = Fixture::new();
    for (config, expected) in [
        (
            r#"{"terminalTitle":["project","status"],"showHeadlessSessions":true}"#,
            HERE,
        ),
        (
            r#"{"terminalTitle":["cwd"],"showHeadlessSessions":"all"}"#,
            INVALID,
        ),
    ] {
        f.home(SETTINGS, config);
        let c = personal(&f);
        assert_eq!(result(&c, PATH, "terminalTitle"), expected);
        assert_eq!(result(&c, PATH, "showHeadlessSessions"), expected);
    }
}

#[test]
fn the_new_voice_object_replaces_the_entire_legacy_one() {
    let f = Fixture::new();
    f.home(SETTINGS, r#"{"live":{"volume":40,"voice":"Fola"}}"#);
    assert_eq!(result(&personal(&f), PATH, "live.volume"), HERE);
    f.home(SETTINGS,r#"{"live":{"volume":40,"voice":"Fola"},"voice":{"voice":"Arlo","unknown":true},"enableTelemetry":true,"$schema":"example"}"#);
    let c = personal(&f);
    for key in ["live.volume", "live.voice"] {
        assert_eq!(
            result(&c, PATH, key),
            ("Overridden", "Higher priority", Some(PATH))
        );
    }
    assert_eq!(result(&c, PATH, "voice.voice"), HERE);
    assert_eq!(
        result(&c, PATH, "voice.unknown"),
        ("Declared", "Loading not checked", None)
    );
    assert_eq!(
        result(&c, PATH, "enableTelemetry"),
        ("Disabled", "Not read", None)
    );
    assert!(!c.items.iter().any(|item| item.name == "$schema"));
}

#[test]
fn proxy_credentials_and_certificate_are_independent_pairs() {
    let f = Fixture::new();
    for (fields, bad, good) in [
        (
            r#""username":"u","address":"proxy:1","certFile":"ca""#,
            "username",
            "address",
        ),
        (
            r#""certFile":"ca","username":"u","password":"pw""#,
            "certFile",
            "username",
        ),
        (
            r#""password":"pw","address":"proxy:1","certFile":"ca""#,
            "password",
            "address",
        ),
    ] {
        f.home(
            SETTINGS,
            &format!(r#"{{"sandboxProxy":{{"http":{{{fields}}}}},"enableTerminalSandbox":true}}"#),
        );
        let c = personal(&f);
        assert_eq!(
            result(&c, PATH, &format!("sandboxProxy.http.{bad}")),
            INVALID
        );
        assert_eq!(
            result(&c, PATH, &format!("sandboxProxy.http.{good}")),
            SIBLING
        );
        assert_eq!(result(&c, PATH, "enableTerminalSandbox"), HERE);
    }
    for (enabled, expected) in [(true, HERE), (false, OFF)] {
        f.home(SETTINGS,&format!(r#"{{"agentMode":"plan","enableTerminalSandbox":{enabled},"sandboxProxy":{{"http":{{"address":"host:1","certFile":"ca"}}}}}}"#));
        assert_eq!(
            result(&personal(&f), PATH, "sandboxProxy.http.address"),
            expected
        );
    }
}

#[test]
fn models_keep_their_names_and_depend_on_direct_gemini_access() {
    let f = Fixture::new();
    let key = "customModelsConfig.customModels.acme.v2/large";
    for (provider, expected) in [
        ("", OFF),
        ("gemini", ("Unconfirmed", "Runtime required", None)),
    ] {
        f.home(SETTINGS,&format!(r#"{{"modelProvider":"{provider}","customModelsConfig":{{"customModels":{{"acme.v2/large":{{"modelName":"gemini-api://example.org/models/m","toolFormatterType":"other"}}}}}}}}"#));
        let c = personal(&f);
        assert_eq!(result(&c, PATH, key), expected);
        assert_eq!(
            serde_json::json!(fact(&c, PATH, key))["content"]["docKey"],
            "customModelsConfig.customModels.<name>"
        );
        assert!(!c.items.iter().any(|item| item.name.ends_with(".modelName")));
    }
    f.home(SETTINGS,r#"{"modelProvider":"gemini","customModelsConfig":{"customModels":{
        "acme.v2/large":{"modelName":"gemini-api://example.org/models/m"},
        "bad":{"modelName":"gemini-api://example.org/models/b","modelFeatures":{"supportsVideo":"no"}},
        "missing":{"label":"none"},"syntax":{"modelName":"bad"}
    }}}"#);
    let c = personal(&f);
    assert_eq!(result(&c, PATH, key), SIBLING);
    for name in ["bad", "missing", "syntax"] {
        assert_eq!(
            result(&c, PATH, &format!("customModelsConfig.customModels.{name}")),
            INVALID
        );
    }
}

#[test]
fn an_invalid_trust_list_cannot_enable_the_project() {
    let f = Fixture::new();
    f.home("repo/AGENTS.md", "rules");
    f.home(SETTINGS, r#"{"trustedWorkspaces":["~/repo",false]}"#);
    let c = opened(&f, "repo");
    assert_eq!(result(&c, PATH, "trustedWorkspaces"), INVALID);
    assert_eq!(
        state(&c, "~/repo/AGENTS.md", "AGENTS.md"),
        ("Unconfirmed", "Trust required")
    );
}

#[test]
fn strict_mode_ignores_allow_rules_but_keeps_denials() {
    let f = Fixture::new();
    f.home(SETTINGS, r#"{"toolPermission":"strict","permissions":{"allow":["command(ls)"],"deny":["command(rm)"]}}"#);
    let c = personal(&f);
    assert_eq!(result(&c, PATH, "permissions.allow"), OFF);
    assert_eq!(result(&c, PATH, "permissions.deny"), HERE);
}

#[test]
fn unavailable_trust_settings_point_to_the_file() {
    let f = Fixture::new();
    f.home("repo/AGENTS.md", "rules");
    f.bytes(SETTINGS, &[0xff, 0x00]);
    let c = opened(&f, "repo");
    assert_eq!(
        result(&c, "~/repo/AGENTS.md", "AGENTS.md"),
        ("Unconfirmed", "Incomplete source", Some(PATH))
    );
}

#[test]
fn plugin_switches_are_settings_and_not_extra_plugins() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/config.json",
        r#"{"plugins":{"kit":{"enabled":true}}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        fact(&c, "~/.gemini/config/config.json", "plugins")
            .category
            .key(),
        "Settings"
    );
}

#[test]
fn unsupported_modifiers_invalidate_only_the_affected_binding() {
    let f = Fixture::new();
    f.home(".gemini/antigravity-cli/keybindings.json",r#"{"$schema":"example","edit.open_editor":["ctrl+super+g"],"cli.clear_screen":["ctrl+l"]}"#);
    let c = personal(&f);
    let file = "~/.gemini/antigravity-cli/keybindings.json";
    assert_eq!(result(&c, file, "edit.open_editor"), INVALID);
    assert_eq!(result(&c, file, "cli.clear_screen"), HERE);
    assert!(!c.items.iter().any(|item| item.name == "$schema"));
}

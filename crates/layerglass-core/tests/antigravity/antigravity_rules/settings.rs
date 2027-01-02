//! Personal settings, keyboard shortcuts, hooks, and MCP servers.
use super::*;

/// The personal MCP file.
const SERVERS: &str = "~/.gemini/config/mcp_config.json";

#[test]
fn a_wrong_setting_falls_back_without_affecting_the_rest() {
    let f = Fixture::new();
    f.home(
        SETTINGS,
        r#"{"$schema":"x","agentMode":"fast","verbosity":"low","historySize":-1,"model":"Gemini 4",
            "editor":"private-editor","permissions":{"allow":["command(ls)"],"deny":[]},
            "hooks":{},"mcpServers":{"docs":{"command":"private-command"}},"later":true,
            "live":{"volume":10},"voice":{"volume":101}}"#,
    );
    let c = personal(&f);
    let path = format!("~/{SETTINGS}");
    for (name, category, value, expected) in [
        (
            "agentMode",
            "Settings",
            None,
            ("Invalid", "Invalid declaration"),
        ),
        ("verbosity", "Settings", None, ("Selected", "Declared here")),
        (
            "historySize",
            "Settings",
            None,
            ("Selected", "Declared here"),
        ),
        ("model", "Models", None, ("Selected", "Declared here")),
        ("editor", "Settings", None, ("Selected", "Declared here")),
        (
            "permissions.allow",
            "Permissions",
            None,
            ("Selected", "Declared here"),
        ),
        ("hooks", "Settings", None, ("Disabled", "Not read")),
        ("mcpServers", "Settings", None, ("Disabled", "Not read")),
        (
            "later",
            "Settings",
            None,
            ("Declared", "Loading not checked"),
        ),
        (
            "live.volume",
            "Settings",
            None,
            ("Overridden", "Higher priority"),
        ),
        (
            "voice.volume",
            "Settings",
            None,
            ("Invalid", "Invalid declaration"),
        ),
    ] {
        let fact = fact(&c, &path, name);
        assert_eq!(fact.category.key(), category, "{name}");
        assert_eq!(fact.value.as_deref(), value, "{name}");
        assert_eq!((fact.state.key(), fact.reason.key()), expected, "{name}");
    }
    use layerglass_core::model::declaration::Content;
    let Some(Content::Setting(editor)) = &fact(&c, &path, "editor").content else {
        panic!()
    };
    assert_eq!(editor.value.text, "private-editor");
    let servers = fact(&c, &path, "mcpServers");
    let Some(Content::Setting(setting)) = &servers.content else {
        panic!()
    };
    assert_eq!(setting.value.entries[1].text, "private-command");
}

#[test]
fn shortcuts_show_their_keys_and_protected_ones_cannot_be_removed() {
    let f = Fixture::new();
    f.home(
        ".gemini/antigravity-cli/keybindings.json",
        r#"{"prompt.insert_newline":["shift+enter","ctrl+j"],"edit.open_editor":[],"cli.exit":[],"cli.clear_screen":"ctrl+l"}"#,
    );
    let c = personal(&f);
    let path = "~/.gemini/antigravity-cli/keybindings.json";
    let newline = fact(&c, path, "prompt.insert_newline");
    let contents = serde_json::json!(newline);
    assert_eq!(
        contents["content"]["value"]["entries"][0]["text"],
        "shift+enter"
    );
    assert_eq!(contents["content"]["value"]["entries"][1]["text"], "ctrl+j");
    assert_eq!(
        state(&c, path, "edit.open_editor"),
        ("Disabled", "Declared here")
    );
    for name in ["cli.exit", "cli.clear_screen"] {
        assert_eq!(
            state(&c, path, name),
            ("Invalid", "Invalid declaration"),
            "{name}"
        );
    }
}

#[test]
fn hooks_are_listed_by_name_with_their_events() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/hooks.json",
        r#"{"lint":{"PostToolUse":[{"matcher":"*","hooks":[{"command":"lint"}]}],"Stop":[{"command":"done"}]},
            "gate":{"enabled":false,"PreToolUse":[{"hooks":[{"command":"gate"}]}]},
            "flat":{"PreToolUse":[{"command":"no group"}]},
            "typo":{"OnStop":[{"command":"x"}]}}"#,
    );
    f.home(
        "repo/.agents/hooks.json",
        r#"{"lint":{"Stop":[{"command":"x"}]}}"#,
    );
    let path = "~/.gemini/config/hooks.json";
    let c = opened(&f, "repo");
    assert_eq!(result(&c, path, "lint"), HERE);
    assert_eq!(
        c.entries(c.files.iter().find(|f| f.path == path).unwrap())
            .filter(|i| i.name == "lint")
            .map(|i| match &declaration(i).content {
                Some(layerglass_core::model::declaration::Content::Hook(h)) => h.event.as_str(),
                _ => panic!(),
            })
            .collect::<Vec<_>>(),
        ["PostToolUse", "Stop"]
    );
    assert_eq!(
        result(&c, path, "gate"),
        ("Disabled", "Declared here", None)
    );
    for name in ["flat", "typo"] {
        assert_eq!(
            result(&c, path, name),
            ("Invalid", "Invalid declaration", None)
        );
    }
    assert_eq!(
        state(&c, "~/repo/.agents/hooks.json", "lint"),
        ("Unconfirmed", "Trust required")
    );
}

#[test]
fn servers_need_exactly_one_connection() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/mcp_config.json",
        "{\"mcpServers\":{ // comment\n\"local\":{\"command\":\"run\"},\"web\":{\"serverUrl\":\"https://example.org\"},\
         \"url\":{\"url\":\"https://example.org\"},\"old\":{\"httpUrl\":\"https://example.org\"},\
         \"both\":{\"command\":\"run\",\"url\":\"https://example.org\"},\"off\":{\"command\":\"run\",\"disabled\":true},\
         \"ignored\":{\"command\":\"run\",\"enabled\":false},}}",
    );
    let c = personal(&f);
    for (name, expected) in [
        ("local", ("Selected", "Declared here")),
        ("web", ("Selected", "Declared here")),
        ("url", ("Selected", "Declared here")),
        // This syntax is no longer supported.
        ("old", ("Invalid", "Missing connection")),
        ("both", ("Unconfirmed", "Invalid declaration")),
        ("off", ("Disabled", "Declared here")),
        // Only `disabled` can disable the server. This key has no effect.
        ("ignored", ("Selected", "Declared here")),
    ] {
        let fact = fact(&c, SERVERS, name);
        assert_eq!((fact.state.key(), fact.reason.key()), expected, "{name}");
    }
}

/// The CLI creates an empty personal file on first run.
#[test]
fn a_blank_server_file_means_no_servers() {
    let f = Fixture::new();
    f.home(".gemini/config/mcp_config.json", "\n");
    let docs = r#"{"mcpServers":{"docs":{"command":"docs"}}}"#;
    f.home("repo/.agents/mcp_config.json", docs);
    let c = trusted(&f, "repo");
    assert_eq!(state(&c, SERVERS, "mcp_config.json"), ("Disabled", "Empty"));
    let own = "~/repo/.agents/mcp_config.json";
    assert_eq!(state(&c, own, "docs"), ("Selected", "Declared here"));
    assert!(c.files.iter().all(|file| file.error.is_none()));
}

#[test]
fn the_same_server_name_depends_on_which_one_is_running() {
    let f = Fixture::new();
    let docs = r#"{"mcpServers":{"docs":{"command":"docs"}}}"#;
    f.home(".gemini/config/mcp_config.json", docs);
    f.home("repo/.agents/mcp_config.json", docs);
    let own = "~/repo/.agents/mcp_config.json";
    let c = trusted(&f, "repo");
    for (path, other) in [(own, SERVERS), (SERVERS, own)] {
        assert_eq!(
            result(&c, path, "docs"),
            ("Unconfirmed", "Runtime required", Some(other))
        );
    }
    // An unreadable project file could contain a server with the same name.
    f.home("repo/.agents/mcp_config.json", "{");
    assert_eq!(
        result(&trusted(&f, "repo"), SERVERS, "docs"),
        ("Unconfirmed", "Incomplete source", Some(own))
    );
}

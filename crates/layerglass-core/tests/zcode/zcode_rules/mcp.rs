//! Tests where sessions look for MCP servers, the required format, and precedence for servers with
//! the same name.
use super::*;

/// ZCode configuration declaring the given servers.
fn servers(text: &str) -> String {
    format!(r#"{{"mcp":{{"servers":{text}}}}}"#)
}

/// The project must be trusted first.
const TRUST: (&str, &str, Option<&str>) = ("Unconfirmed", "Trust required", None);

#[test]
fn sessions_prefer_personal_servers_on_both_clients() {
    for desktop in [Some(false), Some(true), None] {
        let f = Fixture::new();
        install(&f, desktop);
        f.home(
            ".zcode/cli/config.json",
            &servers(r#"{"docs":{"command":"a"}}"#),
        );
        f.home(
            "repo/.zcode/config.json",
            &servers(r#"{"docs":{"command":"b"},"new":{"url":"https://example.org"}}"#),
        );
        let c = project(&f);
        let user = ("Selected", "Higher priority", Some(PROJECT));
        let repo = ("Overridden", "Higher priority", Some(CONFIG));
        assert_eq!(result(&c, CONFIG, "docs"), user, "{desktop:?}");
        assert_eq!(result(&c, PROJECT, "docs"), repo, "{desktop:?}");
        assert_eq!(result(&c, PROJECT, "new"), TRUST, "{desktop:?}");
    }
}

#[test]
fn a_disabled_personal_server_hides_the_project_server() {
    let on = servers(r#"{"docs":{"command":"a"}}"#);
    let off = servers(r#"{"docs":{"command":"a","enabled":false}}"#);
    for client in [Some(false), Some(true), None] {
        let f = Fixture::new();
        install(&f, client);
        f.home(".zcode/cli/config.json", &off);
        f.home("repo/.zcode/config.json", &on);
        let c = project(&f);
        assert_eq!(fact(&c, CONFIG, "docs").state, State::Disabled);
        assert_eq!(fact(&c, PROJECT, "docs").state, State::Overridden);
    }
}

#[test]
fn nearer_project_files_replace_farther_ones() {
    let f = Fixture::new();
    install_cli(&f);
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    let paths = [
        "repo/zcode.json",
        "repo/.zcode/config.json",
        "repo/app/zcode.json",
        "repo/app/.zcode/config.json",
    ];
    for path in paths {
        f.home(path, &servers(r#"{"docs":{"command":"a"}}"#));
    }
    let c = project_at(&f, "repo/app");
    for pair in paths.windows(2) {
        assert_eq!(
            result(&c, &format!("~/{}", pair[0]), "docs"),
            (
                "Overridden",
                "Higher priority",
                Some(format!("~/{}", pair[1]).as_str())
            )
        );
    }
    assert_eq!(
        fact(&c, "~/repo/app/.zcode/config.json", "docs").reason,
        Reason::TrustRequired
    );
}

#[test]
fn sessions_also_read_zcode_json() {
    for desktop in [Some(false), Some(true), None] {
        let f = Fixture::new();
        install(&f, desktop);
        f.home(
            ".zcode/cli/config.json",
            &servers(r#"{"docs":{"command":"a"}}"#),
        );
        f.home(
            "repo/zcode.json",
            &servers(r#"{"docs":{"command":"b"},"new":{"command":"c"}}"#),
        );
        let c = project(&f);
        let path = "~/repo/zcode.json";
        assert_eq!(
            fact(&c, CONFIG, "docs").state,
            State::Selected,
            "{desktop:?}"
        );
        assert_eq!(result(&c, path, "new"), TRUST);
        assert_eq!(fact(&c, path, "docs").state, State::Overridden);
    }
}

#[test]
fn sessions_use_the_same_server_format() {
    let cases = [
        (r#"{"command":"a","args":["x"],"env":{"K":"v"}}"#, true),
        (r#"{"type":"remote","url":"https://example.org"}"#, true),
        (r#"{"url":"u","http_headers":{"A":"b"},"timeout":3}"#, true),
        (
            r#"{"command":"a","environment":{"K":"v"},"startup_timeout_sec":1}"#,
            true,
        ),
        (
            r#"{"command":"a","alwaysLoad":true,"isolation":"workspace"}"#,
            true,
        ),
        (
            r#"{"type":"http","url":"u","oauth":{"type":"authorization_code","scope":""}}"#,
            true,
        ),
        (r#"{"command":"a","description":"x"}"#, false),
        (r#"{"command":"a","url":"u"}"#, false),
        (r#"{"type":"streamableHttp","url":"u"}"#, false),
        (r#"{"command":"a","args":[1]}"#, false),
        (r#"{"command":"a","timeoutMs":0}"#, false),
        (r#"{"type":"http","command":"a"}"#, false),
        (r#"{"command":""}"#, false),
        ("{}", false),
        ("[]", false),
    ];
    for (text, valid) in cases {
        for client in [Some(false), Some(true), None] {
            let f = Fixture::new();
            install(&f, client);
            f.home(
                ".zcode/cli/config.json",
                &servers(&format!(r#"{{"s":{text}}}"#)),
            );
            let c = personal(&f);
            let expected = if valid {
                HERE
            } else {
                ("Invalid", "Invalid declaration", None)
            };
            assert_eq!(result(&c, CONFIG, "s"), expected, "{text} {client:?}");
        }
    }
}

#[test]
fn an_invalid_entry_does_not_hide_a_valid_one() {
    let f = Fixture::new();
    install_cli(&f);
    f.home(
        ".zcode/cli/config.json",
        &servers(r#"{"docs":{"command":1}}"#),
    );
    f.home(
        "repo/.zcode/config.json",
        &servers(r#"{"docs":{"command":"a"}}"#),
    );
    let c = project(&f);
    assert_eq!(fact(&c, CONFIG, "docs").state, State::Invalid);
    assert_eq!(result(&c, PROJECT, "docs"), TRUST);
}

#[test]
fn the_compatible_file_needs_an_empty_native_list() {
    let compatible = r#"{"mcpServers":{"other":{"command":"a"}}}"#;
    let path = "~/.agents/mcp.json";
    let hidden = ("Overridden", "Ignored compatibility file", Some(CONFIG));
    for (native, expected) in [
        (servers("{}"), None),
        (servers(r#"{"a":{"command":"x"}}"#), Some(hidden)),
        (servers(r#"{"a":{}}"#), None),
        (
            r#"{"ui":{"theme":1},"mcp":{"servers":{"a":{"command":"x"}}}}"#.to_owned(),
            None,
        ),
        ("{".to_owned(), None),
    ] {
        for client in [Some(false), Some(true), None] {
            let f = Fixture::new();
            install(&f, client);
            f.home(".zcode/cli/config.json", &native);
            f.home(".agents/mcp.json", compatible);
            let c = personal(&f);
            let name = if expected == Some(hidden) {
                "mcp.json"
            } else {
                "other"
            };
            assert_eq!(
                result(&c, path, name),
                expected.unwrap_or(HERE),
                "{native} {client:?}"
            );
        }
    }
}

#[test]
fn sessions_skip_servers_from_a_rejected_file() {
    let text = r#"{"ui":{"theme":1},"mcp":{"servers":{"a":{"command":"x"}}}}"#;
    for client in [Some(false), Some(true), None] {
        let f = Fixture::new();
        install(&f, client);
        f.home(".zcode/cli/config.json", text);
        let c = personal(&f);
        assert_eq!(fact(&c, CONFIG, "ui.theme").state, State::Invalid);
        assert!(c.listed("MCP").is_empty());
    }
}

#[test]
fn the_feature_switch_disconnects_every_server() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"features":{"mcp":false},"mcp":{"servers":{"a":{"command":"x"},"b":{}}}}"#,
    );
    f.home(
        "repo/.zcode/config.json",
        &servers(r#"{"c":{"command":"x"}}"#),
    );
    let c = project(&f);
    let closed = ("Disabled", "Switched off", Some(CONFIG));
    assert_eq!(result(&c, CONFIG, "a"), closed);
    assert_eq!(result(&c, PROJECT, "c"), closed);
    assert_eq!(fact(&c, CONFIG, "b").state, State::Invalid);
}

#[test]
#[allow(clippy::disallowed_methods)]
fn an_unreadable_project_file_does_not_affect_personal_servers() {
    for client in [Some(false), Some(true), None] {
        let f = Fixture::new();
        install(&f, client);
        f.home(
            ".zcode/cli/config.json",
            &servers(r#"{"a":{"command":"x"}}"#),
        );
        let config = f.home("repo/.zcode/config.json", "{}");
        std::fs::hard_link(config, f.path("copy.json")).unwrap();
        assert_eq!(
            fact(&project(&f), CONFIG, "a").state.key(),
            "Selected",
            "{client:?}"
        );
    }
}

#[test]
fn sessions_skip_retired_computer_use_servers() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json",&servers(r#"{
        "computer-use":{"command":"plain"},
        "host":{"command":"plain","environment":{"ZCODE_PLUGIN_ID":"Computer-Use@Zcode-Plugins-Official "}},
        "tool":{"command":"/bin/zcode-cua/"},
        "pkg":{"command":"uvx","args":["git+https://example.org/zcode-cua.git@v1"]},
        "module":{"command":"python","args":["-m","zcode_cua.server"]},
        "node_repl":{"command":"zcode-cua"},
        "proxy":{"command":"zcode-cua-proxy"}
    }"#));
    let c = personal(&f);
    for name in ["computer-use", "host", "tool", "pkg", "module"] {
        assert_eq!(
            result(&c, CONFIG, name),
            ("Disabled", "Not read", None),
            "{name}"
        );
    }
    for name in ["node_repl", "proxy"] {
        assert_eq!(result(&c, CONFIG, name), HERE);
    }
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        &servers(r#"{"computer-use":{"type":"http","url":"https://example.org"}}"#),
    );
    assert_eq!(result(&personal(&f), CONFIG, "computer-use"), HERE);
}

#[test]
fn a_repository_server_resolves_cwd_from_the_configuration_owner() {
    for (file, cwd, script) in [
        ("zcode.json", "", "svc.js"),
        (".zcode/config.json", "", "svc.js"),
        (
            ".zcode/config.json",
            r#","cwd":"scripts""#,
            "scripts/svc.js",
        ),
    ] {
        let f = Fixture::new();
        install_cli(&f);
        f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
        f.home(
            &format!("repo/{file}"),
            &servers(&format!(
                r#"{{"svc":{{"command":"node","args":["./svc.js"]{cwd}}}}}"#
            )),
        );
        f.home(&format!("repo/{script}"), "root");
        f.home(&format!("repo/sub/{script}"), "sub");
        let c = project_at(&f, "repo/sub");
        let usage = &fact(&c, &format!("~/repo/{file}"), "svc").uses[0];
        assert_eq!(usage.text, format!("~/repo/{script}"));
        assert!(usage.file.is_some());
    }
}

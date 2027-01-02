//! Reports malformed server and hook declarations under their own kinds and explains that the error
//! invalidates the entire configuration.
use super::*;
use layerglass_core::model::{DefinitionShape, Detail, DiagnosticState, Expected, Kind};

/// A fixture with the verified version installed and `config` as the personal configuration.
fn with(config: &str) -> Fixture {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    f.home(".codex/config.toml", config);
    f
}

/// All Codex diagnostics on the tool page.
fn all(scan: &Scan) -> Vec<ConfigurationDiagnostic> {
    rules::setup_diagnostics(scan.report(), &[])
        .into_iter()
        .find(|setup| setup.tool == ToolId::Codex)
        .unwrap()
        .diagnostics
}

/// The sole diagnostic's kind, reason, line number, and whether it invalidates the entire
/// configuration.
fn only(scan: &Scan) -> (KindId, DiagnosticReason, u32, bool) {
    let mut issues = all(scan);
    assert_eq!(issues.len(), 1, "{issues:?}");
    let issue = issues.remove(0);
    let from = issue.source.lines.unwrap().from;
    (issue.kind, issue.reason, from, issue.blocks_configuration)
}

fn required(field: &str) -> DiagnosticReason {
    DiagnosticReason::RequiredFields {
        fields: vec![field.to_owned()],
    }
}

fn refused(key: &str, expected: Expected) -> DiagnosticReason {
    DiagnosticReason::RefusedValue {
        key: key.into(),
        place: None,
        expected: vec![expected],
    }
}

#[test]
fn a_server_codex_cannot_read_stops_the_whole_configuration() {
    let conflict = DiagnosticReason::TransportConflict;
    for (server, reason, line) in [
        ("args = ['x']", required("command / url"), 1),
        ("enabled = false", required("command / url"), 1),
        (
            "command = 'x'\nurl = 'https://x.invalid'",
            conflict.clone(),
            3,
        ),
        (
            "command = 'x'\nbearer_token_env_var = 'X'",
            conflict.clone(),
            3,
        ),
        ("url = 'https://x.invalid'\ncwd = '/tmp'", conflict, 3),
        ("command = 5", refused("command", Expected::Text), 2),
        (
            "command = 'x'\nargs = 'y'",
            refused("args", Expected::List),
            3,
        ),
    ] {
        let f = with(&format!("[mcp_servers.docs]\n{server}\n"));
        assert_eq!(
            only(&scan(&f.roots)),
            (KindId::CodexMcp, reason, line, true),
            "{server}"
        );
    }
}

#[test]
fn an_empty_command_only_affects_that_server() {
    for server in ["command = ''", "url = ''"] {
        let f = with(&format!("[mcp_servers.docs]\n{server}\n"));
        let field = server.split(' ').next().unwrap();
        assert_eq!(
            only(&scan(&f.roots)),
            (KindId::CodexMcp, required(field), 2, false),
            "{server}"
        );
    }
}

#[test]
fn a_server_that_is_switched_off_still_has_to_be_readable() {
    let f = with("[mcp_servers.docs]\nenabled = false\n");
    let issues = all(&scan(&f.roots));
    assert_eq!(issues[0].state, DiagnosticState::Problem);
}

#[test]
fn an_unverified_version_only_says_the_server_is_unusable() {
    let f = with("[mcp_servers.docs]\nargs = ['x']\n");
    f.system("opt/homebrew/Caskroom/codex/0.181.0/codex", "");
    let (_, _, _, blocks) = only(&scan(&f.roots));
    assert!(!blocks);
}

#[test]
fn a_hook_codex_cannot_read_stops_the_whole_configuration() {
    let missing = |name: &str| DiagnosticReason::RefusedValue {
        key: "hooks".into(),
        place: Some(1),
        expected: vec![Expected::Field { name: name.into() }],
    };
    for (hooks, reason, line) in [
        ("Stop = 5", refused("Stop", Expected::List), 2),
        (
            "Stop = [\n{ hooks = 5 }]",
            refused("hooks", Expected::List),
            3,
        ),
        (
            "Stop = [{ hooks = [\n{ command = 'x' }] }]",
            missing("type"),
            3,
        ),
        (
            "Stop = [{ hooks = [\n{ type = 'command' }] }]",
            missing("command"),
            3,
        ),
        (
            "Stop = [{ hooks = [\n{ type = 'command', command = 'x', timeout = 'y' }] }]",
            refused(
                "timeout",
                Expected::Whole {
                    least: 0,
                    most: i64::MAX,
                },
            ),
            3,
        ),
    ] {
        let f = with(&format!("[hooks]\n{hooks}\n"));
        assert_eq!(
            only(&scan(&f.roots)),
            (KindId::CodexHooks, reason, line, true),
            "{hooks}"
        );
    }
}

#[test]
fn the_row_of_the_hook_or_server_shows_the_problem() {
    for config in [
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = 'command'\ncommand = 'x'\ntimeout = 'y'\n",
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = 'command'\n",
        "[mcp_servers.docs]\ncommand = 'x'\nargs = 'y'\n",
    ] {
        let f = with(config);
        let scan = scan(&f.roots);
        let issue = all(&scan).remove(0);
        let mut kinds = codex(&scan).setups[0].kinds.iter();
        let kind = kinds.find(|kind| kind.id == issue.kind).unwrap();
        assert_eq!(
            issue.source.item.as_ref(),
            Some(&kind.items[0].id),
            "{config}"
        );
    }
}

#[test]
fn empty_groups_are_valid_and_skipped_hooks_do_not_block_startup() {
    let f = with("[[hooks.Stop]]\nmatcher = 'x'\n");
    assert!(all(&scan(&f.roots)).is_empty());
    let f = with("[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = 'prompt'\nprompt = 'x'\n");
    let (kind, reason, _, blocks) = only(&scan(&f.roots));
    assert_eq!(
        (kind, reason, blocks),
        (KindId::CodexHooks, DiagnosticReason::SkippedHook, false)
    );
    let f = with("");
    f.home(".codex/hooks.json", r#"{"hooks": {"Stop": 5}}"#);
    let (kind, _, _, blocks) = only(&scan(&f.roots));
    assert_eq!((kind, blocks), (KindId::CodexHooks, false));
}

fn hook_commands(kinds: &[Kind]) -> Vec<&str> {
    let mut commands = kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .unwrap()
        .items
        .iter()
        .map(|item| {
            let Detail::Hook(hook) = &item.detail else {
                panic!()
            };
            hook.runs.as_str()
        })
        .collect::<Vec<_>>();
    commands.sort();
    commands
}

#[test]
fn system_user_and_trusted_project_ignore_unknown_hook_keys_and_allow_empty_groups() {
    let f = Fixture::new();
    let config = |name: &str| {
        format!(
            r#"
[hooks]
FutureEvent = "unknown"
[[hooks.Stop]]
matcher = "any"
[[hooks.Stop]]
hooks = [{{type = "command", command = "echo {name}"}}]
"#
        )
    };
    f.system("etc/codex/config.toml", &config("system"));
    f.home(
        ".codex/config.toml",
        &format!(
            "{}\n[projects.'{}']\ntrust_level = 'trusted'\n",
            config("user"),
            f.path("work/app").display()
        ),
    );
    f.home("work/app/.codex/config.toml", &config("project"));
    let scanned = scan(&f.roots);
    let current = &codex(&scanned).setups[0];
    assert_eq!(hook_commands(&current.kinds), ["echo system", "echo user"]);
    let project = layerglass_core::rules::project_configuration(
        scanned.report(),
        current,
        &current.projects[0],
    );
    assert_eq!(
        hook_commands(&project.kinds),
        ["echo project", "echo system", "echo user"]
    );
    let mut issues = all(&scanned);
    issues.extend(
        project
            .diagnostics
            .into_iter()
            .filter(|issue| issue.kind == KindId::CodexHooks),
    );
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn standalone_files_and_plugin_manifests_use_the_same_known_hook_events() {
    let f = with("[plugins.'keeper@market']\nenabled = true\n");
    let events = |source: &str| {
        serde_json::json!({
            "Stop":[{"matcher":"any"},{"hooks":[{"type":"command","command":source}]}],
            "FutureEvent":[{"hooks":[{"type":"command","command":"unknown"}]}],
            "windows_managed_dir":"ignored"
        })
    };
    f.home(
        ".codex/hooks.json",
        &serde_json::json!({"hooks":events("file")}).to_string(),
    );
    f.home(
        ".codex/plugins/cache/market/keeper/1.0.0/.codex-plugin/plugin.json",
        &serde_json::json!({"name":"keeper","version":"1.0.0","hooks":events("plugin")})
            .to_string(),
    );
    let scanned = scan(&f.roots);
    let commands = hook_commands(&codex(&scanned).setups[0].kinds);
    let issues = all(&scanned);
    assert_eq!(commands, ["file", "plugin"], "{issues:?}");
    assert!(issues.is_empty(), "{issues:?}");

    f.home(".codex/hooks.json", r#"{"hooks":{"Stop":[{"hooks":1}]}}"#);
    let scanned = scan(&f.roots);
    let issues = all(&scanned);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(matches!(
        issues[0].reason,
        DiagnosticReason::Structure {
            expected: DefinitionShape::List
        }
    ));
}

#[test]
fn a_project_can_complete_or_break_a_server() {
    let project = |personal: &str, own: &str| {
        let f = Fixture::new();
        f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
        let trusted = format!(
            "[projects.\"{}\"]\ntrust_level = 'trusted'\n",
            f.path("project").display()
        );
        f.home(".codex/config.toml", &format!("{personal}\n{trusted}"));
        f.home("project/.codex/config.toml", own);
        let scan = scan(&f.roots);
        let setup = &codex(&scan).setups[0];
        let page = rules::project_configuration(scan.report(), setup, &setup.projects[0]);
        page.diagnostics
            .iter()
            .filter(|issue| issue.blocks_configuration)
            .count()
    };
    let server = "[mcp_servers.docs]\n";
    for (personal, own, blocking) in [
        ("args = ['x']", "command = 'x'\n", 0),
        ("command = 'x'", "enabled = false\n", 0),
        ("command = 'x'", "url = 'https://x.invalid'\n", 1),
        ("args = ['x']", "startup_timeout_sec = 5\n", 1),
    ] {
        assert_eq!(
            project(&format!("{server}{personal}"), &format!("{server}{own}")),
            blocking,
            "{personal} + {own}"
        );
    }
    // When the project declares the same event, the personal declaration drops out of the merged
    // result.
    assert_eq!(project("[hooks]\nStop = 5", "[hooks]\nStop = []\n"), 0);
    assert_eq!(project("[hooks]\nStop = []", "[hooks]\nStop = 5\n"), 1);
    // When `filters` and `exclude` appear in separate files, only the latter survives the merge.
    let policy = "[shell_environment_policy]\n";
    assert_eq!(
        project(
            &format!("{policy}filters = {{ 'A*' = 'include' }}"),
            &format!("{policy}exclude = ['B*']\n")
        ),
        0
    );
}

#[test]
fn a_syntax_error_stops_the_whole_configuration_only_where_it_is_read() {
    let f = with("model = \n");
    let (_, reason, _, blocks) = only(&scan(&f.roots));
    assert!(matches!(reason, DiagnosticReason::Syntax { .. }) && blocks);

    for (level, blocking) in [("trusted", true), ("untrusted", false)] {
        let f = Fixture::new();
        let project = f.path("project");
        f.home(
            ".codex/config.toml",
            &format!(
                "[projects.\"{}\"]\ntrust_level = '{level}'\n",
                project.display()
            ),
        );
        f.home("project/.codex/config.toml", "model = \n");
        let scan = scan(&f.roots);
        let setup = &codex(&scan).setups[0];
        let page = rules::project_configuration(scan.report(), setup, &setup.projects[0]);
        let blocks: Vec<_> = page
            .diagnostics
            .iter()
            .map(|issue| issue.blocks_configuration)
            .collect();
        assert_eq!(blocks, [blocking], "{level}");
    }
}

//! Tests unreadable values, the lines they appear on, what's expected there, and when the result is
//! inconclusive.
use super::*;
use layerglass_core::model::Expected;

/// Returns the line and expected content for each unreadable value on the tool page when the
/// verified version is installed.
fn refused(config: &str) -> Vec<(u32, Vec<Expected>)> {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    f.home(".codex/config.toml", config);
    values(on_the_tool_page(&scan(&f.roots)))
}

/// Keeps only unreadable values.
fn values(found: Vec<Found>) -> Vec<(u32, Vec<Expected>)> {
    found
        .into_iter()
        .filter_map(|(reason, line, _)| match reason {
            DiagnosticReason::RefusedValue { expected, .. } => Some((line, expected)),
            _ => None,
        })
        .collect()
}

fn words(words: &[&str]) -> Vec<Expected> {
    let word = |text: &&str| Expected::Word {
        text: (*text).to_owned(),
    };
    words.iter().map(word).collect()
}

fn whole(least: i64, most: i64) -> Vec<Expected> {
    vec![Expected::Whole { least, most }]
}

fn between(least: &str, most: Option<&str>) -> Vec<Expected> {
    vec![Expected::Between {
        least: least.into(),
        most: most.map(str::to_owned),
    }]
}

fn missing(name: &str) -> Vec<Expected> {
    vec![Expected::Field { name: name.into() }]
}

#[test]
fn the_wrong_key_is_named_and_a_list_item_is_counted() {
    for (config, name, item) in [
        ("model = 5", "model", None),
        ("tui.notifications = 3", "notifications", None),
        ("notify = ['say', 1]", "notify", Some(2)),
    ] {
        let f = Fixture::new();
        f.home(".codex/config.toml", config);
        let found = on_the_tool_page(&scan(&f.roots));
        let [(DiagnosticReason::RefusedValue { key, place, .. }, _, _)] = &found[..] else {
            panic!("{config}: {found:?}");
        };
        assert_eq!((key.as_str(), *place), (name, item), "{config}");
    }
}

#[test]
fn a_secret_written_as_a_key_stays_hidden() {
    let secret = format!("ghp_{}", "x1Y2".repeat(9));
    for config in [
        format!("[model_providers.proxy]\nname = 'x'\nhttp_headers = {{ {secret} = 5 }}"),
        format!("[mcp_servers.docs]\ncommand = 'x'\nenv = {{ {secret} = 5 }}"),
        format!("[model_providers.{secret}]\nbase_url = 'https://x.invalid'"),
    ] {
        let f = Fixture::new();
        f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
        f.home(".codex/config.toml", &config);
        let scan = scan(&f.roots);
        let diagnostics = rules::setup_diagnostics(scan.report(), &[]);
        let text = serde_json::to_string(&diagnostics).unwrap();
        assert!(text.contains("refusedValue"), "{config}");
        assert!(!text.contains(&secret), "{text}");
        let report = serde_json::to_string(scan.report()).unwrap();
        assert!(!report.contains(&secret), "{config}");
    }
}

#[test]
fn each_wrong_type_says_what_belongs_there() {
    let mut approval = words(&["on-request", "never", "on-failure"]);
    approval.push(Expected::Table);
    for (config, expected) in [
        ("hide_agent_reasoning = 'yes'", vec![Expected::Switch]),
        ("model = 5", vec![Expected::Text]),
        ("notify = 'say'", vec![Expected::List]),
        ("notify = ['say', 1]", vec![Expected::Text]),
        ("history = true", vec![Expected::Table]),
        (
            "model_verbosity = 'loud'",
            words(&["low", "medium", "high"]),
        ),
        ("approval_policy = 'sometimes'", approval),
        ("model_context_window = 1.5", whole(i64::MIN, i64::MAX)),
        (
            "model_context_window = 200_000.0",
            whole(i64::MIN, i64::MAX),
        ),
        ("project_doc_max_bytes = -1", whole(0, i64::MAX)),
        ("mcp_oauth_callback_port = 70_000", whole(0, 65_535)),
        ("tui.max_conversation_width = 10", whole(20, 65_535)),
        ("tui.mouse_scroll_speed = -1", vec![Expected::Positive]),
        (
            "features.guardianv2.review_threshold = 2",
            between("0", Some("1")),
        ),
        (
            "features.guardianv2.max_action_tokens = 5",
            whole(100, 100_000),
        ),
        (
            "projects.'/x'.trust_level = 'yes'",
            words(&["trusted", "untrusted"]),
        ),
        ("features.web_search_request = 'on'", vec![Expected::Switch]),
        ("features.multi_agent_v2.typo = 1", vec![Expected::Absent]),
        (
            "features.multi_agent_v2.min_wait_timeout_ms = -1",
            whole(0, i64::MAX),
        ),
        ("model_reasoning_effort = ''", vec![Expected::Text]),
        ("history = ['none']", vec![Expected::Table]),
        (
            "otel.exporter = { otlp-http = { endpoint = 'x', protocol = 'json' }, more = 1 }",
            vec![Expected::Absent],
        ),
        (
            "mcp_servers.docs = { command = 'docs', startup_timeout_sec = '30' }",
            between("0", Some("18446744073709550000")),
        ),
        (
            "mcp_servers.docs = { command = 'docs', tool_timeout_sec = -1 }",
            between("0", Some("18446744073709550000")),
        ),
        (
            "mcp_servers.docs = { command = 'docs', env = { PORT = 1 } }",
            vec![Expected::Text],
        ),
        (
            "tui.keymap.global.open_transcript = 'ctrl+s'",
            vec![Expected::Shortcut],
        ),
        (
            "tui.keymap.list.accept = ['enter', 'ctrl-x a b']",
            vec![Expected::Shortcut],
        ),
        ("forced_chatgpt_workspace_id = 'a,b'", vec![Expected::List]),
        (
            "shell_environment_policy = { filters = { 'A*' = 'include' }, exclude = ['B*'] }",
            vec![Expected::Absent],
        ),
    ] {
        assert_eq!(
            refused(&format!("# Instructions\n{config}\n")),
            [(2, expected)],
            "{config}"
        );
    }
}

#[test]
fn older_spellings_and_unknown_keys_still_load() {
    for config in [
        "approval_policy = 'on-failure'",
        "approvals_reviewer = 'guardian_subagent'",
        "tools.web_search = true",
        "agents.max_threads = 4",
        "sandbox_mode = 'read-only'\npermissions.dev.filesystem.'/tmp' = 'none'",
        "model_context_window = 0x7FFF_FFFF_FFFF",
        "tui.mouse_scroll_speed = 2",
        "model_reasoning_effort = 'something-new'",
        "typo = 1",
        "tui.typo = 1",
        "tui.keymap.list.accept = []",
        "tui.keymap.list.accept = ['enter', 'ctrl-x ctrl-s']",
        "tui.keymap.list.typo = 'ctrl+s'",
        "history.typo = 'x'",
        "features.typo = true",
        "features.multi_agent_v2 = false",
        "history = []",
        "tui.status_line_provider = 5",
        "mcp_servers.docs = { command = 'docs', typo = 1 }",
    ] {
        assert_eq!(refused(config), [], "{config}");
    }
}

#[test]
fn a_custom_provider_needs_a_name_and_built_in_ones_stay_as_they_are() {
    for (config, expected) in [
        (
            "proxy]\nbase_url = 'https://proxy.invalid'",
            vec![(1, missing("name"))],
        ),
        ("proxy]\nname = ' '", vec![(1, missing("name"))]),
        (
            "proxy]\nname = 'Proxy'\nbase_url = 'https://proxy.invalid'",
            vec![],
        ),
        (
            "proxy]\nname = 'Proxy'\naws = { region = 'us-east-1' }",
            vec![(3, vec![Expected::Absent])],
        ),
        ("ollama]\nname = 'Mine'", vec![(1, vec![Expected::Absent])]),
        (
            "openai]\nbase_url = 'https://proxy.invalid'",
            vec![(2, vec![Expected::Absent])],
        ),
        (
            "openai]\nmodel_catalog_url = 'https://chatgpt.com/models'\nwire_api = 'responses'",
            vec![],
        ),
        ("amazon-bedrock]\naws = { region = 'us-east-1' }", vec![]),
        (
            "amazon-bedrock]\nenv_key = 'KEY'",
            vec![(2, vec![Expected::Absent])],
        ),
    ] {
        assert_eq!(
            refused(&format!("[model_providers.{config}\n")),
            expected,
            "{config}"
        );
    }
}

#[test]
fn an_unverified_version_only_reports_the_wrong_kind_of_value() {
    let config = "model_verbosity = 'loud'\nmodel = 5\nhide_agent_reasoning = {}\nfeatures.multi_agent_v2.typo = 1\n";
    let f = Fixture::new();
    f.home(".codex/config.toml", config);
    let text = (2, vec![Expected::Text]);
    assert_eq!(
        values(on_the_tool_page(&scan(&f.roots))),
        std::slice::from_ref(&text)
    );
    f.system("opt/homebrew/Caskroom/codex/0.181.0/codex", "");
    assert_eq!(values(on_the_tool_page(&scan(&f.roots))), [text]);
}

#[test]
fn only_the_values_left_after_merging_count() {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    f.home(
        ".codex/config.toml",
        &format!(
            "model_verbosity = 'loud'\n[projects.\"{}\"]\ntrust_level = 'trusted'\n",
            f.path("project").display()
        ),
    );
    f.home("project/AGENTS.md", "Instructions");
    let wrong = (1, words(&["low", "medium", "high"]));
    let inherited = scan(&f.roots);
    assert_eq!(
        values(in_the_project(&inherited)),
        std::slice::from_ref(&wrong)
    );

    f.home("project/.codex/config.toml", "model_verbosity = 'low'\n");
    let replaced = scan(&f.roots);
    assert_eq!(values(on_the_tool_page(&replaced)), [wrong]);
    assert_eq!(values(in_the_project(&replaced)), []);

    // Keys a project can't set are removed first, so errors in them don't affect startup.
    f.home(
        "project/.codex/config.toml",
        "model_verbosity = 'low'\nnotify = 'say'\nmodel = 5\n",
    );
    let project = scan(&f.roots);
    assert_eq!(
        values(in_the_project(&project)),
        [(3, vec![Expected::Text])]
    );
}

#[test]
fn one_mistake_is_reported_once() {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    for config in [
        "profile = 5",
        "approval_policy = 'untrusted'",
        "model_providers.proxy = { name = 'Proxy', wire_api = 'chat' }",
        "mcp_servers.docs = 5",
        "mcp_servers.docs = { command = 5 }",
        "hooks.Stop = 5",
        "hooks.Stop = [{ hooks = 5 }]",
    ] {
        f.home(".codex/config.toml", &format!("{config}\n"));
        let scan = scan(&f.roots);
        let issues = rules::setup_diagnostics(scan.report(), &[])
            .into_iter()
            .find(|setup| setup.tool == ToolId::Codex)
            .unwrap()
            .diagnostics;
        assert_eq!(issues.len(), 1, "{config}: {issues:?}");
    }
}

#[test]
fn hidden_agent_limit_keeps_its_integer_type() {
    for n in [0, 60] {
        assert!(refused(&format!("agents.job_max_runtime_seconds={n}")).is_empty());
    }
    for value in ["-1", "{}", "'60'"] {
        assert!(!refused(&format!("agents.job_max_runtime_seconds={value}")).is_empty());
    }
}

#[test]
fn hidden_thread_store_requires_an_id() {
    let config = "experimental_thread_store={type='in_memory',id='scratch'}";
    assert!(refused(config).is_empty());
    for fields in ["type='in_memory'", "type='in_memory',id=2"] {
        assert!(!refused(&format!("experimental_thread_store={{{fields}}}")).is_empty());
    }
}

fn with_project(user: &str, project: &str) -> Fixture {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.180.0/codex", "");
    f.home(
        ".codex/config.toml",
        &format!(
            "{user}\n[projects.'{}']\ntrust_level='trusted'",
            f.path("app").display()
        ),
    );
    f.home("app/.codex/config.toml", project);
    f
}

#[test]
fn invalid_values_precede_admin_fallback() {
    let f = with_project("approval_policy='bogus'", "model='sample'");
    f.system(
        "etc/codex/requirements.toml",
        "allowed_approval_policies=['never']",
    );
    let result = scan(&f.roots);
    for found in [on_the_tool_page(&result), in_the_project(&result)] {
        assert_eq!(values(found).len(), 1);
    }
}

#[test]
fn shell_filters_reject_case_duplicates_in_each_layer() {
    assert!(
        !refused("shell_environment_policy.filters={Test='include',TEST='exclude'}").is_empty()
    );
}

#[test]
fn shell_filters_and_legacy_fields_are_checked_before_merging() {
    let f = with_project(
        "shell_environment_policy.filters={TEST='exclude'}\nshell_environment_policy.exclude=['A']",
        "shell_environment_policy.exclude=['B']",
    );
    let s = scan(&f.roots);
    let found = values(in_the_project(&s));
    assert!(!found.is_empty());
    assert_eq!(found, values(on_the_tool_page(&s)));
    let f = with_project(
        "shell_environment_policy.filters={TEST='exclude'}",
        "shell_environment_policy.exclude=['B']",
    );
    assert!(values(in_the_project(&scan(&f.roots))).is_empty());
}

#[test]
fn custom_permission_names_cannot_use_reserved_prefixes() {
    assert!(
        !refused("sandbox_mode='read-only'\n[permissions.':dev']\nextends=':workspace'").is_empty()
    );
    for choice in [":workspace", ":dev"] {
        assert!(
            !refused(&format!(
                "default_permissions='{choice}'\n[permissions.':dev']\nextends=':workspace'"
            ))
            .is_empty()
        );
    }
}

fn mitm(value: &str) -> Vec<(u32, Vec<Expected>)> {
    refused(&format!(
        "default_permissions='dev'\n[permissions.dev]\nextends=':workspace'\n[permissions.dev.network.mitm]\n{value}"
    ))
}

#[test]
fn mitm_rejects_unknown_fields() {
    assert!(!mitm("version=2\ntypo=1").is_empty());
}

#[test]
fn mitm_actions_need_operations_and_scoped_actions_need_version_two() {
    for action in [
        "version=2\nactions.blank={}",
        "actions.blank.strip_request_headers=[]",
        "actions.set.inject_request_headers=[{placeholder='X'}]",
    ] {
        assert!(!mitm(action).is_empty(), "{action}");
    }
    let hook = "hooks.send={host='demo',methods=['GET'],path_prefixes=['/'],schemes=['https'],action=['keep']}";
    assert!(!mitm(hook).is_empty());
    assert!(mitm(&format!("version=2\n{hook}")).is_empty());
    assert!(mitm("actions.keep.strip_request_headers=['test']").is_empty());
    assert!(mitm("version=2\nactions.set.inject_request_headers=[{placeholder='X'}]").is_empty());
}

#[test]
fn gcp_credential_files_must_be_absolute() {
    assert!(!refused("[model_providers.gcp]\ncredential_file='relative.json'").is_empty());
    assert!(refused("[model_providers.gcp]\ncredential_file='/test/info.json'").is_empty());
}

#[test]
fn shortcuts_refuse_unicode_format_characters() {
    for key in ['\u{200B}', '\u{ad}', '\u{e007e}'] {
        assert!(!refused(&format!("tui.keymap.list.move_down='{key}'")).is_empty());
    }
}

#[test]
fn scroll_speed_must_be_finite() {
    for number in ["nan", "inf", "-inf"] {
        assert!(!refused(&format!("tui.mouse_scroll_speed={number}")).is_empty());
    }
}

#[test]
fn timeout_seconds_must_fit_a_duration() {
    for number in ["1e25", "inf", "nan", "1.8446744073709552e19"] {
        assert!(
            !refused(&format!(
                "[mcp_servers.demo]\ncommand='fake'\ntool_timeout_sec={number}"
            ))
            .is_empty()
        );
    }
    assert!(
        refused("[mcp_servers.demo]\ncommand='fake'\ntool_timeout_sec=1.844674407370955e19")
            .is_empty()
    );
}

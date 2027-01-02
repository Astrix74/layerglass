//! Checks settings files, global configuration, keyboard shortcuts, and custom themes in a
//! temporary home folder.
// Writes fixtures only in temporary directories.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{
    Cloud, ConfigDomain, Detail, FileMeta, FileRole, Group, Item, Keybinding, Kind, KindId,
    Language, MarkKind, ParseErrorCode, Provider, Report, Scope, Setting, Shape, Source, Theme,
    UseHow, UseState,
};
use layerglass_core::search::{file_search_setups, read_query, search};
use layerglass_core::{Scan, keybinding_action, scan, setting_sentence};

fn settings(report: &Report) -> &Kind {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .expect("a settings kind")
}

fn item<'a>(report: &'a Report, name: &str) -> &'a Item {
    settings(report)
        .items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no row {name}"))
}

fn setting<'a>(report: &'a Report, name: &str) -> &'a Setting {
    match &item(report, name).detail {
        Detail::Setting(s) => s,
        other => panic!("{name} isn't a setting: {other:?}"),
    }
}

fn file<'a>(report: &'a Report, path: &str) -> &'a FileMeta {
    report
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no file {path}"))
}

const SETTINGS: &str = r#"{
  "model": "opus",
  "permissions": {
    "allow": ["Bash(cargo test:*)", "Read"],
    "deny": ["Read(./.env)"],
    "alow": ["typo"]
  },
  "env": {
    "GITHUB_TOKEN": "ghp_SETTINGSabcdefghijklmnopqrstuvwxyz01",
    "DISABLE_TELEMETRY": "1"
  },
  "hooks": {
    "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "~/guard.sh" }] }],
    "Stop": []
  },
  "autoConnectIde": true,
  "allowManagedHooksOnly": true,
  "madeUpKey": 3
}
"#;

#[test]
fn keys_are_listed_with_their_official_topic_and_where_they_are() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", SETTINGS);
    let s = scan(&fx.roots);
    let r = s.report();
    let names: Vec<&str> = settings(r).items.iter().map(|i| i.name.as_str()).collect();
    // The official documentation describes `permissions` by subkey, so each subkey gets its own
    // settings row.
    assert_eq!(
        names,
        [
            "model",
            "permissions.allow",
            "permissions.deny",
            "permissions.alow",
            "env",
            "hooks",
            "autoConnectIde",
            "allowManagedHooksOnly",
            "madeUpKey"
        ]
    );
    let model = item(r, "model");
    assert_eq!((model.group, model.source), (Group::Settings, Source::User));
    assert_eq!(model.lines.map(|l| (l.from, l.to)), Some((2, 2)));
    let model = setting(r, "model");
    assert_eq!(model.topic.as_deref(), Some("model-and-responses"));
    assert_eq!(
        (model.value.shape, model.value.text.as_str()),
        (Shape::String, "opus")
    );
    assert!(model.only_in.is_empty());

    let allow = setting(r, "permissions.allow");
    assert_eq!(allow.topic.as_deref(), Some("permission-settings"));
    assert_eq!((allow.value.shape, allow.value.count), (Shape::List, 2));
    let rules: Vec<&str> = allow
        .value
        .entries
        .iter()
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(rules, ["Bash(cargo test:*)", "Read"]);
    assert_eq!(
        allow.value.entries[0]
            .written
            .as_ref()
            .expect("source")
            .lines
            .from,
        4
    );
    assert_eq!(
        setting(r, "permissions.alow").topic,
        None,
        "a typo isn't in the docs"
    );

    let hooks = setting(r, "hooks");
    assert_eq!((hooks.value.shape, hooks.value.count), (Shape::Map, 2));
    let events: Vec<(Option<&str>, u32)> = hooks
        .value
        .entries
        .iter()
        .filter(|e| e.depth == 0)
        .map(|e| (e.name.as_deref(), e.count))
        .collect();
    assert_eq!(events, [(Some("PreToolUse"), 1), (Some("Stop"), 0)]);
    assert_eq!(
        item(r, "hooks").lines.map(|l| (l.from, l.to)),
        Some((12, 15))
    );

    // The official reference assigns these keys to other files.
    assert_eq!(setting(r, "autoConnectIde").only_in, [Scope::Global]);
    assert_eq!(
        setting(r, "allowManagedHooksOnly").only_in,
        [Scope::Managed]
    );
    assert_eq!(setting(r, "madeUpKey").topic, None);
    assert_eq!(setting(r, "madeUpKey").value.shape, Shape::Literal);

    let card = file(r, "~/.claude/settings.json");
    assert_eq!(card.role, Some(FileRole::UserSettings));
    assert_eq!(settings(r).files, std::slice::from_ref(&card.id));
}

#[test]
fn a_secret_value_is_masked_and_revealed_by_its_number() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", SETTINGS);
    let s = scan(&fx.roots);
    let r = s.report();
    let env = setting(r, "env");
    let token = &env.value.entries[0];
    assert_eq!(token.name.as_deref(), Some("GITHUB_TOKEN"));
    assert_eq!(token.text, "••••••••");
    let n = token.secret.expect("a secret number");
    let card = file(r, "~/.claude/settings.json");
    let shown = s
        .reveal_secret(&card.id, n, &card.revision)
        .expect("revealed");
    assert_eq!(shown, "ghp_SETTINGSabcdefghijklmnopqrstuvwxyz01");
    assert_eq!(env.value.entries[1].text, "1");
}

#[test]
fn the_last_of_a_repeated_key_is_the_one_listed() {
    let fx = Fixture::new();
    fx.home(
        ".claude/settings.json",
        "{\n  \"model\": \"a\",\n  \"model\": \"b\"\n}\n",
    );
    let s = scan(&fx.roots);
    let rows = &settings(s.report()).items;
    assert_eq!(rows.len(), 1, "one id per key");
    assert_eq!(setting(s.report(), "model").value.text, "b");
    assert_eq!(rows[0].lines.map(|l| l.from), Some(3));
}

#[test]
fn the_global_config_file_lists_only_the_keys_the_docs_give_it() {
    let fx = Fixture::new();
    fx.home(
        ".claude.json",
        r#"{
  "numStartups": 12,
  "autoConnectIde": true,
  "model": "opus",
  "mcpServers": {},
  "projects": { "/Users/you/x": { "hasTrustDialogAccepted": true } },
  "customApiKeyResponses": { "approved": ["sk-ant-fragment-1234"], "rejected": [] },
  "oauthAccount": { "organizationType": "claude_max", "billingType": "stripe_subscription" }
}
"#,
    );
    std::fs::create_dir_all(fx.path(".claude")).expect("folder");
    let s = scan(&fx.roots);
    let r = s.report();
    let names: Vec<&str> = settings(r).items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["autoConnectIde"]);
    assert!(setting(r, "autoConnectIde").only_in.is_empty());
    let global = file(r, "~/.claude.json");
    assert_eq!(global.role, Some(FileRole::GlobalConfig));
    assert_eq!(global.secrets, 1, "the key fragment in the list is masked");
    assert_eq!(
        r.tools[0].setups[0].provider,
        Some(Provider::AccountRecord {
            plan: Some("Claude Max".into())
        })
    );
}

#[test]
fn managed_settings_come_first_then_their_drop_ins_by_name() {
    let fx = Fixture::new();
    let dir = "Library/Application Support/ClaudeCode";
    fx.system(
        &format!("{dir}/managed-settings.json"),
        "{\"model\": \"sonnet\"}\n",
    );
    fx.system(
        &format!("{dir}/managed-settings.d/20-b.json"),
        "{\"cleanupPeriodDays\": 7}\n",
    );
    fx.system(
        &format!("{dir}/managed-settings.d/10-a.json"),
        "{\"allowManagedHooksOnly\": true}\n",
    );
    fx.system(
        &format!("{dir}/managed-settings.d/.hidden.json"),
        "{\"x\": 1}\n",
    );
    fx.system(
        &format!("{dir}/managed-settings.d/notes.txt"),
        "not settings\n",
    );
    fx.home(".claude/settings.json", "{\"model\": \"opus\"}\n");
    let s = scan(&fx.roots);
    let r = s.report();
    let cards: Vec<&str> = settings(r)
        .files
        .iter()
        .map(|id| {
            r.files
                .iter()
                .find(|f| &f.id == id)
                .expect("file")
                .path
                .as_str()
        })
        .collect();
    assert_eq!(
        cards,
        [
            "/Library/Application Support/ClaudeCode/managed-settings.json",
            "/Library/Application Support/ClaudeCode/managed-settings.d/10-a.json",
            "/Library/Application Support/ClaudeCode/managed-settings.d/20-b.json",
            "~/.claude/settings.json",
        ]
    );
    let managed: Vec<(&str, Source)> = settings(r)
        .items
        .iter()
        .map(|i| (i.name.as_str(), i.source))
        .collect();
    assert_eq!(
        managed,
        [
            ("model", Source::Managed),
            ("allowManagedHooksOnly", Source::Managed),
            ("cleanupPeriodDays", Source::Managed),
            ("model", Source::User),
        ]
    );
    let Detail::Setting(hooks_only) = &settings(r).items[1].detail else {
        panic!("a setting");
    };
    assert!(
        hooks_only.only_in.is_empty(),
        "a managed-only key in a managed file is in place"
    );
}

#[test]
fn a_broken_settings_file_lists_no_keys_and_says_where() {
    let fx = Fixture::new();
    fx.home(
        ".claude/settings.json",
        "{\n  \"model\": \"opus\",\n  \"effortLevel\": \"high\"\n  \"theme\": \"dark\"\n}\n",
    );
    let s = scan(&fx.roots);
    let r = s.report();
    let card = file(r, "~/.claude/settings.json");
    let error = card.error.expect("a parse error");
    assert_eq!(
        (error.line, error.column, error.code),
        (4, 3, ParseErrorCode::ExpectedCommaOrBrace)
    );
    assert!(settings(r).items.is_empty());
    assert_eq!(
        settings(r).files,
        std::slice::from_ref(&card.id),
        "the card stays, so the file can be opened"
    );
    let view = s.read_file(&card.id).expect("the whole file still opens");
    assert!(view.text.contains("\"effortLevel\": \"high\""));
    let marks: Vec<(MarkKind, u32)> = view.marks.iter().map(|m| (m.kind, m.line)).collect();
    assert_eq!(marks, [(MarkKind::Error, 4)]);
}

#[test]
fn the_whole_file_labels_each_key_the_docs_describe() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", SETTINGS);
    let s = scan(&fx.roots);
    let r = s.report();
    let card = file(r, "~/.claude/settings.json");
    let view = s.read_file(&card.id).expect("view");
    let keys: Vec<(u32, &str, bool)> = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Key)
        .map(|m| (m.line, m.key.as_deref().unwrap_or(""), m.item.is_some()))
        .collect();
    assert_eq!(
        keys,
        [
            (2, "model", true),
            (3, "permissions", false),
            (4, "permissions.allow", true),
            (5, "permissions.deny", true),
            (6, "permissions.alow", true),
            (8, "env", true),
            (12, "hooks", true),
            (16, "autoConnectIde", true),
            (17, "allowManagedHooksOnly", true),
            (18, "madeUpKey", true),
        ]
    );
    let model = view
        .marks
        .iter()
        .find(|m| m.key.as_deref() == Some("model"))
        .expect("mark");
    assert_eq!((model.start, model.end), (2, 9), "the key with its quotes");
    let note = |line: u32| {
        view.marks
            .iter()
            .find(|m| m.kind == MarkKind::Key && m.line == line)
            .expect("mark")
            .note
            .as_ref()
    };
    let sentence = |key: &str| setting_sentence(r.tools[0].id, ConfigDomain::Config, key);
    assert!(note(2).is_some());
    assert_eq!(note(2), sentence("model"));
    assert_eq!(note(3), sentence("permissions"));
    assert_eq!(note(18), None, "a key the docs don't list");
    assert_eq!(model.item.as_deref(), Some(item(r, "model").id.as_str()));
}

#[test]
fn keybindings_are_one_row_per_keystroke() {
    let fx = Fixture::new();
    fx.home(
        ".claude/keybindings.json",
        r#"{
  "bindings": [
    { "context": "Chat", "bindings": { "ctrl+e": "chat:externalEditor", "ctrl+s": null } },
    { "context": "Global", "bindings": { "ctrl+t": "app:toggleTodos" } },
    { "context": "Chat", "bindings": { "ctrl+e": "chat:stash" } }
  ]
}
"#,
    );
    let s = scan(&fx.roots);
    let r = s.report();
    let rows: Vec<(&str, &str, Option<&str>)> = settings(r)
        .items
        .iter()
        .map(|i| match &i.detail {
            Detail::Keybinding(Keybinding { context, action }) => {
                (i.name.as_str(), context.as_str(), action.as_deref())
            }
            other => panic!("not a keybinding: {other:?}"),
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("ctrl+s", "Chat", None),
            ("ctrl+t", "Global", Some("app:toggleTodos")),
            ("ctrl+e", "Chat", Some("chat:stash")),
        ]
    );
    let card = file(r, "~/.claude/keybindings.json");
    assert_eq!(card.role, Some(FileRole::Keybindings));
    let view = s.read_file(&card.id).expect("view");
    let labelled: Vec<(u32, Option<&str>, bool)> = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Key)
        .map(|m| (m.line, m.key.as_deref(), m.item.is_some()))
        .collect();
    assert_eq!(
        labelled,
        [
            (3, Some("chat:externalEditor"), false),
            (3, None, true),
            (4, Some("app:toggleTodos"), true),
            (5, Some("chat:stash"), true)
        ],
        "the keystroke bound again on line 5 opens nothing on line 3"
    );
    assert!(
        view.marks
            .iter()
            .filter(|m| m.kind == MarkKind::Key)
            .all(|m| m.note.as_ref() == m.key.as_deref().and_then(keybinding_action))
    );
}

#[test]
fn custom_themes_are_listed_and_the_theme_setting_points_at_one() {
    let fx = Fixture::new();
    fx.home(
        ".claude/themes/paper.json",
        "{\n  \"name\": \"Paper\",\n  \"base\": \"light\",\n  \"overrides\": { \"claude\": \"#5046e5\", \"success\": \"#16a34a\" }\n}\n",
    );
    fx.home(".claude/themes/.draft.json", "{}\n");
    fx.home(".claude/settings.json", "{ \"theme\": \"custom:paper\" }\n");
    let s = scan(&fx.roots);
    let r = s.report();
    let paper = item(r, "paper");
    assert_eq!((paper.group, paper.lines), (Group::Themes, None));
    let Detail::Theme(Theme {
        label,
        base,
        overrides,
    }) = &paper.detail
    else {
        panic!("not a theme");
    };
    assert_eq!(
        (label.as_deref(), base.as_deref()),
        (Some("Paper"), Some("light"))
    );
    assert_eq!(overrides, &["claude", "success"]);
    let picks = &setting(r, "theme").uses[0];
    assert_eq!((picks.how, picks.state), (UseHow::Select, UseState::Found));
    assert_eq!(picks.item.as_deref(), Some(paper.id.as_str()));

    fx.home(".claude/settings.json", "{ \"theme\": \"custom:gone\" }\n");
    let s = scan(&fx.roots);
    assert_eq!(
        setting(s.report(), "theme").uses[0].state,
        UseState::Missing
    );
    fx.home(".claude/settings.json", "{ \"theme\": \"dark\" }\n");
    let s = scan(&fx.roots);
    assert!(
        setting(s.report(), "theme").uses.is_empty(),
        "a built-in preset isn't a file"
    );
}

#[test]
fn the_provider_host_is_checked_before_display_normalization() {
    let f = Fixture::new();
    let synthetic = format!("AKIA{}", "0".repeat(16));
    f.home(
        ".claude/settings.json",
        &format!(r#"{{"env":{{"ANTHROPIC_BASE_URL":"https://{synthetic}.invalid"}}}}"#),
    );
    assert_eq!(scan(&f.roots).report().tools[0].setups[0].provider, None);
}

#[cfg(unix)]
#[test]
fn sensitive_policy_target_does_not_reveal_a_fallback_provider() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://personal.invalid"}}"#,
    );
    f.home(".env", "{}");
    std::os::unix::fs::symlink(
        f.roots.home.join(".env"),
        f.roots.home.join(".claude/remote-settings.json"),
    )
    .unwrap();
    let snapshot = scan(&f.roots);
    let setup = &snapshot.report().tools[0].setups[0];
    assert_eq!(setup.provider, None);
    assert_eq!(
        setup.provider_issue,
        Some(layerglass_core::model::ProviderIssue::Unreadable)
    );
}

#[test]
fn broken_selected_settings_hide_the_lower_priority_endpoint() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://personal.invalid"}}"#,
    );
    assert!(
        scan(&f.roots).report().tools[0].setups[0]
            .provider
            .is_some()
    );
    f.home(".claude/remote-settings.json", "{");
    let snapshot = scan(&f.roots);
    let setup = &snapshot.report().tools[0].setups[0];
    assert_eq!(setup.provider, None);
    assert_eq!(
        setup.provider_issue,
        Some(layerglass_core::model::ProviderIssue::Unreadable)
    );
}

#[test]
fn claude_distinguishes_missing_and_unreadable_account_information() {
    use layerglass_core::model::ProviderIssue;

    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    let provider_issue = || scan(&f.roots).report().tools[0].setups[0].provider_issue;
    assert_eq!(provider_issue(), Some(ProviderIssue::NoRecord));
    f.home(".claude.json", "{");
    assert_eq!(provider_issue(), Some(ProviderIssue::Unreadable));
    f.home(
        ".claude.json",
        r#"{"oauthAccount":{"organizationType":"unknown"}}"#,
    );
    assert_eq!(provider_issue(), Some(ProviderIssue::Unknown));
    f.home(
        ".claude.json",
        r#"{"oauthAccount":{"organizationType":"claude_pro"}}"#,
    );
    assert_eq!(provider_issue(), None);
}

#[test]
fn account_identity_is_independent_of_an_unrecognized_organization_type() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    for organization in [r#""future-kind""#, "null"] {
        f.home(
            ".claude.json",
            &format!(r#"{{"oauthAccount":{{"accountUuid":"account-1","organizationType":{organization}}}}}"#),
        );
        assert_eq!(
            scan(&f.roots).report().tools[0].setups[0].provider,
            Some(Provider::AccountRecord { plan: None })
        );
    }
    f.home(".claude.json", r#"{"oauthAccount":{"accountUuid":" "}}"#);
    assert_eq!(scan(&f.roots).report().tools[0].setups[0].provider, None);
}

#[test]
fn the_saved_account_gives_its_email_and_plan() {
    use layerglass_core::model::LoginEvidence;

    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    for (kind, tier, plan) in [
        ("claude_pro", "default_claude_ai", Some("Claude Pro")),
        (
            "claude_max",
            "default_claude_max_20x",
            Some("Claude Max 20x"),
        ),
        ("claude_max", "future", Some("Claude Max")),
        ("future", "default_claude_max_20x", None),
    ] {
        f.home(
            ".claude.json",
            &format!(
                r#"{{"oauthAccount":{{"accountUuid":"private-id","emailAddress":"me@example.com","organizationType":"{kind}","organizationRateLimitTier":"{tier}"}}}}"#
            ),
        );
        let result = scan(&f.roots);
        assert_eq!(
            result.report().tools[0].setups[0].login,
            Some(LoginEvidence::Saved {
                method: Provider::AccountRecord {
                    plan: plan.map(Into::into)
                },
                email: Some("me@example.com".into()),
                source: "~/.claude.json".into(),
            })
        );
        assert!(!format!("{:?}", result.report().tools).contains("private-id"));
    }
}

#[test]
fn credentials_file_is_metadata_only_and_is_not_proof_of_an_account() {
    use layerglass_core::model::LoginEvidence;

    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(".claude/.credentials.json", "");
    assert_eq!(
        scan(&f.roots).report().tools[0].setups[0].login,
        Some(LoginEvidence::Missing)
    );
    f.home(".claude/.credentials.json", "synthetic-unparsed");
    for account in ["{}", r#"{"organizationType":"future-kind"}"#] {
        f.home(".claude.json", &format!(r#"{{"oauthAccount":{account}}}"#));
        assert_eq!(
            scan(&f.roots).report().tools[0].setups[0].login,
            Some(LoginEvidence::CredentialsFile)
        );
    }
    f.home(".claude.json", "{}");
    let result = scan(&f.roots);
    let setup = &result.report().tools[0].setups[0];
    assert_eq!(setup.login, Some(LoginEvidence::CredentialsFile));
    assert_eq!(setup.provider, None);
    assert!(
        !serde_json::to_string(result.report())
            .unwrap()
            .contains("synthetic-unparsed")
    );
}

#[cfg(unix)]
#[test]
fn a_link_is_not_a_local_credentials_file_or_a_missing_account() {
    use layerglass_core::model::LoginEvidence;

    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let other = f.home("outside", "fixture-only");
    f.link(&other, ".claude/.credentials.json");
    let result = scan(&f.roots);
    let setup = &result.report().tools[0].setups[0];
    assert_eq!(setup.login, Some(LoginEvidence::Unreadable));
    assert_eq!(setup.provider, None);
}

#[test]
fn the_provider_comes_from_settings_before_the_login() {
    let pro = || Provider::AccountRecord {
        plan: Some("Claude Pro".into()),
    };
    let provider = |user: &str, managed: Option<&str>| {
        let fx = Fixture::new();
        fx.home(".claude/settings.json", user);
        fx.home(
            ".claude.json",
            "{\"oauthAccount\": {\"organizationType\": \"claude_pro\"}}\n",
        );
        if let Some(m) = managed {
            fx.system(
                "Library/Application Support/ClaudeCode/managed-settings.json",
                m,
            );
        }
        let result = scan(&fx.roots);
        let setup = &result.report().tools[0].setups[0];
        assert_eq!(
            setup.login,
            Some(layerglass_core::model::LoginEvidence::Saved {
                method: pro(),
                email: None,
                source: "~/.claude.json".into(),
            })
        );
        setup.provider.clone()
    };
    assert_eq!(provider("{}", None), Some(pro()));
    assert_eq!(
        provider(
            r#"{"env": {"ANTHROPIC_BASE_URL": "https://open.bigmodel.cn/api/anthropic"}}"#,
            None
        ),
        Some(Provider::Endpoint {
            host: "open.bigmodel.cn".into()
        })
    );
    assert_eq!(
        provider(r#"{"apiKeyHelper": "~/bin/key.sh"}"#, None),
        Some(Provider::ApiKey)
    );
    assert_eq!(
        provider(
            r#"{"env": {"ANTHROPIC_BASE_URL": "https://a.example"}}"#,
            Some(r#"{"env": {"ANTHROPIC_BASE_URL": "https://b.example"}}"#)
        ),
        Some(Provider::Endpoint {
            host: "b.example".into()
        }),
        "the administrator's value wins"
    );
    assert_eq!(
        provider(
            r#"{"env": {"ANTHROPIC_BASE_URL": "https://a.example", "CLAUDE_CODE_USE_BEDROCK": "1"}}"#,
            None
        ),
        Some(Provider::Cloud {
            cloud: Cloud::Bedrock
        }),
        "a cloud platform comes first"
    );
    assert_eq!(
        provider(r#"{"env": {"CLAUDE_CODE_USE_VERTEX": "0"}}"#, None),
        Some(pro()),
        "a switch set to 0 is off"
    );

    let fx = Fixture::new();
    fx.home(".claude/settings.json", "{}\n");
    assert_eq!(
        scan(&fx.roots).report().tools[0].setups[0].provider,
        None,
        "no login recorded"
    );
}

#[test]
fn settings_secrets_never_leave_the_core_unasked() {
    let fx = Fixture::new();
    // Cover numeric values under sensitive keys and in the `env` table as well as ordinary secrets.
    fx.home(
        ".claude/settings.json",
        &SETTINGS
            .replacen(
                r#""model": "opus","#,
                r#""model": "opus", "password": 73914286,"#,
                1,
            )
            .replacen(
                r#""DISABLE_TELEMETRY": "1""#,
                r#""DB_PASSWORD": 73914286"#,
                1,
            ),
    );
    fx.home(
        ".claude.json",
        r#"{"customApiKeyResponses": {"approved": ["CANARY-fragment-1"]}, "mcpServers": {"x": {"headers": {"Authorization": "Bearer CANARYbearer12345678"}}}}"#,
    );
    let s = scan(&fx.roots);
    let mut everything = serde_json::to_string(s.report()).expect("json");
    for f in &s.report().files {
        everything
            .push_str(&serde_json::to_string(&s.read_file(&f.id).expect("view")).expect("json"));
    }
    assert!(!everything.contains("CANARY"), "a nested secret leaked");
    assert!(
        !everything.contains("ghp_SETTINGS"),
        "a settings secret leaked"
    );
    assert!(!everything.contains("73914286"), "a numeric secret leaked");
    let password = setting(s.report(), "password");
    assert!(password.value.secret.is_some(), "the number is a secret");
    let query = read_query("73914286");
    let report = s.report();
    let hits = s
        .search_text_until(
            &file_search_setups(report, &[], &query),
            &query.file_words,
            None,
            || false,
        )
        .hits;
    assert!(hits.is_empty(), "file search found a numeric secret");
    assert!(
        search(report, &[], &query, &hits, None, Language::En)
            .iter()
            .all(|g| g.results.is_empty()),
        "search found a numeric secret"
    );
}

#[test]
fn setting_ids_stay_the_same_when_read_again() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", SETTINGS);
    let ids = |s: &Scan| {
        settings(s.report())
            .items
            .iter()
            .map(|i| i.id.clone())
            .collect::<Vec<_>>()
    };
    let first = ids(&scan(&fx.roots));
    // Moving a key to another line in the file shouldn't change its ID.
    fx.home(
        ".claude/settings.json",
        &SETTINGS.replacen("{\n", "{\n\n\n", 1),
    );
    assert_eq!(ids(&scan(&fx.roots)), first);
}

#[test]
fn the_error_mark_covers_a_whole_character() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", "{\"a\": é}\n");
    let s = scan(&fx.roots);
    let card = file(s.report(), "~/.claude/settings.json");
    let view = s.read_file(&card.id).expect("view");
    let error = view
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Error)
        .expect("error mark");
    assert_eq!(
        (error.start, error.end),
        (6, 7),
        "é is one UTF-16 unit, not cut in half"
    );
}

#[test]
fn names_actions_and_theme_fields_arrive_masked() {
    let fx = Fixture::new();
    fx.home(
        ".claude/keybindings.json",
        r#"{"bindings": [{"context": "Chat", "bindings": {
  "ctrl+k": {"cmd": "curl -H 'Authorization: Bearer CANARYbinding1234567890'"},
  "ghp_CANARYkeystrokeabcdefghijklmnop": "chat:submit"
}}]}"#,
    );
    fx.home(
        ".claude/themes/t.json",
        r#"{"name": "ghp_CANARYthemeabcdefghijklmnopqr", "base": "dark"}"#,
    );
    fx.home(
        ".claude/settings.json",
        r#"{"env": {"ghp_CANARYnameabcdefghijklmnopqrs": "1"}, "ghp_CANARYkeyabcdefghijklmnopqrst": true}"#,
    );
    let s = scan(&fx.roots);
    let report = serde_json::to_string(s.report()).expect("json");
    assert!(
        !report.contains("CANARY"),
        "a secret in a name, an action or a theme field leaked: {report}"
    );
    let action = settings(s.report())
        .items
        .iter()
        .find_map(|i| match &i.detail {
            Detail::Keybinding(Keybinding {
                action: Some(a), ..
            }) if i.name == "ctrl+k" => Some(a.clone()),
            _ => None,
        })
        .expect("ctrl+k");
    assert!(action.contains("••••••••"), "{action}");
}

#[test]
fn a_parent_the_docs_dont_describe_gets_no_label() {
    let fx = Fixture::new();
    fx.home(
        ".claude/settings.json",
        "{\n  \"remote\": {\n    \"defaultEnvironmentId\": \"env-1\"\n  }\n}\n",
    );
    let s = scan(&fx.roots);
    let r = s.report();
    assert_eq!(
        setting(r, "remote.defaultEnvironmentId").topic.as_deref(),
        Some("remote-desktop-and-notifications")
    );
    let view = s
        .read_file(&file(r, "~/.claude/settings.json").id)
        .expect("view");
    let keys: Vec<(u32, Option<&str>)> = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Key)
        .map(|m| (m.line, m.key.as_deref()))
        .collect();
    assert_eq!(keys, [(3, Some("remote.defaultEnvironmentId"))]);
}

#[test]
fn a_dotted_name_and_a_nested_key_are_different_items() {
    let fx = Fixture::new();
    fx.home(
        ".claude/settings.json",
        r#"{"permissions": {"allow": ["A"]}, "permissions.allow": ["B"]}"#,
    );
    let s = scan(&fx.roots);
    let rows = &settings(s.report()).items;
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].id, rows[1].id);
    let topics: Vec<Option<&str>> = rows
        .iter()
        .map(|i| match &i.detail {
            Detail::Setting(st) => st.topic.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(
        topics,
        [Some("permission-settings"), None],
        "the dotted name isn't the documented key"
    );
}

#[test]
fn a_blank_key_or_an_unknown_account_kind_isnt_taken_for_a_provider() {
    let provider = |settings: &str, account: &str| {
        let fx = Fixture::new();
        fx.home(".claude/settings.json", settings);
        fx.home(".claude.json", &format!("{{\"oauthAccount\": {account}}}"));
        scan(&fx.roots).report().tools[0].setups[0].provider.clone()
    };
    let account_record = Some(Provider::AccountRecord {
        plan: Some("Claude Max".into()),
    });
    let pro_account = r#"{"organizationType": "claude_max"}"#;
    assert_eq!(
        provider(r#"{"env": {"ANTHROPIC_API_KEY": ""}}"#, pro_account),
        account_record
    );
    assert_eq!(
        provider(r#"{"apiKeyHelper": null}"#, pro_account),
        account_record
    );
    assert_eq!(
        provider("{}", r#"{"organizationType": "api_org"}"#),
        None,
        "an unknown kind isn't named"
    );
    assert_eq!(provider("{}", "{}"), None);
}

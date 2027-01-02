use super::*;
use layerglass_core::model::declaration::RelationKind;

const MANAGED: &str = "/Library/Managed Preferences/ai.opencode.managed.plist";
const SYSTEM: &str = "/Library/Application Support/opencode/opencode.json";

fn disabled(c: &Reported, file: &str, items: &[&str], source: &str) {
    check(c, file, items, Disabled, SwitchedOff, Some(source));
    for name in items {
        let link = &fact(c, file, name).relations[0];
        assert_eq!(link.kind, RelationKind::SwitchedOffBy);
        assert!(
            c.files
                .iter()
                .any(|f| f.id == link.file && f.path == source)
        );
    }
}

#[test]
fn earlier_global_policies_outweigh_project_allows_and_file_suffixes() {
    let f = Fixture::new();
    f.home(
        &HOME[2..],
        r#"{"policies":[{"action":"provider.use","resource":"team","effect":"deny"}]}"#,
    );
    f.home(
        &SECOND[2..],
        r#"{"policies":[{"action":"provider.use","resource":"team","effect":"allow"}]}"#,
    );
    f.home(&LOCAL[2..], r#"{"providers":{"team":{},"local":{}},"policies":[{"action":"provider.use","resource":"team","effect":"allow"}]}"#);
    let c = project(&f);
    disabled(&c, LOCAL, &["providers.team"], HOME);
    check(
        &c,
        LOCAL,
        &["providers.local"],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn system_jsonc_outranks_json_and_managed_preferences_outrank_both() {
    let f = Fixture::new();
    f.home(
        &HOME[2..],
        r#"{"providers":{"a":{},"b":{},"c":{}},"disabled_providers":["a","b"]}"#,
    );
    f.system(
        &SYSTEM[1..],
        r#"{"policies":[{"action":"provider.use","resource":"*","effect":"allow"}]}"#,
    );
    let system_jsonc = format!("{SYSTEM}c");
    f.system(&system_jsonc[1..], r#"{"disabled_providers":["a","c"]}"#);
    let c = personal(&f);
    disabled(&c, HOME, &["providers.a", "providers.c"], &system_jsonc);
    assert_eq!(fact(&c, HOME, "providers.b").state, Selected);
    f.system(&MANAGED[1..],r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>policies</key><array><dict><key>action</key><string>provider.use</string><key>resource</key><string>a</string><key>effect</key><string>allow</string></dict></array></dict></plist>"#);
    let c = personal(&f);
    assert_eq!(fact(&c, HOME, "providers.a").state, Selected);
    disabled(&c, HOME, &["providers.c"], &system_jsonc);
}

#[test]
fn last_match_in_one_document_wins_even_for_the_same_file() {
    let c = layers(
        r#"{"providers":{"first":{},"second":{},"third":{},"fourth":{}},
      "policies":[{"action":"provider.use","resource":"first","effect":"allow"},{"action":"provider.use","resource":"bad","effect":"ask"},{"action":"provider.use","resource":"third","effect":"deny"}],
      "experimental":{"policies":[{"action":"provider.use","resource":"third","effect":"allow"},{"action":"provider.use","resource":"second","effect":"allow"}]},
      "disabled_providers":["second","third",false],"enabled_providers":["second","third"]}"#,
        "{}",
    );
    check(
        &c,
        HOME,
        &["providers.first", "providers.second"],
        Selected,
        DeclaredHere,
        None,
    );
    disabled(&c, HOME, &["providers.third", "providers.fourth"], HOME);
}

#[test]
fn provider_lists_rename_only_legacy_ids_and_allow_one() {
    let c = layers(
        r#"{"enabled_providers":["azure-cognitive-services",false],"disabled_providers":["google-vertex-anthropic"]}"#,
        r#"{"provider":{"azure-cognitive-services":{},"google-vertex-anthropic":{}},"providers":{"team":{},"azure-cognitive-services":{}}}"#,
    );
    check(
        &c,
        LOCAL,
        &["provider.azure-cognitive-services"],
        Selected,
        DeclaredHere,
        None,
    );
    disabled(
        &c,
        LOCAL,
        &[
            "provider.google-vertex-anthropic",
            "providers.team",
            "providers.azure-cognitive-services",
        ],
        HOME,
    );
    let c = layers(
        r#"{"disabled_providers":["google-vertex-anthropic"]}"#,
        r#"{"providers":{"google-vertex":{}}}"#,
    );
    disabled(&c, LOCAL, &["providers.google-vertex"], HOME);
}

#[test]
fn empty_enabled_list_denies_all_but_invalid_items_alone_do_not() {
    for (list, state) in [
        ("[]", Disabled),
        ("[42,null]", Selected),
        ("false", Selected),
    ] {
        let c = layers(
            &format!(r#"{{"enabled_providers":{list}}}"#),
            r#"{"providers":{"demo":{}}}"#,
        );
        assert_eq!(fact(&c, LOCAL, "providers.demo").state, state, "{list}");
    }
}

#[test]
fn legacy_prefixes_route_to_resources_and_only_active_entries_change() {
    let f = Fixture::new();
    f.home(
        &HOME[2..],
        r#"{"mcp":{"servers":{"docs":{"type":"local","command":["a"]}}},
        "policies":[{"action":"integration.use","effect":"deny","resource":"mcp:doc?"},
        {"action":"integration.use","effect":"deny","resource":"skill:review"},
        {"action":"integration.use","effect":"deny","resource":"plugin:team"}]}"#,
    );
    f.home(&LOCAL[2..],r#"{"mcp":{"servers":{"docs":{"type":"local","command":["b"]},"docx":{}}},"plugins":["team@2"]}"#);
    f.home(
        ".config/opencode/skills/review/SKILL.md",
        "---\nname: title\n---\nbody",
    );
    f.home(
        "repo/.opencode/skills/review/SKILL.md",
        "---\nname: alias\n---\nbody",
    );
    let c = project(&f);
    disabled(&c, LOCAL, &["docs", "team@2"], HOME);
    disabled(
        &c,
        "~/repo/.opencode/skills/review/SKILL.md",
        &["review"],
        HOME,
    );
    assert_eq!(fact(&c, HOME, "docs").state, Overridden);
    assert_eq!(fact(&c, LOCAL, "docx").state, Invalid);
    assert_eq!(
        fact(&c, "~/.config/opencode/skills/review/SKILL.md", "review").state,
        Overridden
    );
}

#[test]
fn wildcard_matches_the_whole_value_and_treats_punctuation_literally() {
    let c = layers(
        r#"{"policies":[{"action":"provider.use","effect":"deny","resource":"*"},
        {"action":"provider.use","effect":"allow","resource":"team\\[x].?"},
        {"action":"provider.use","effect":"allow","resource":"base *"}]}"#,
        r#"{"providers":{"team/[x].a":{},"team/[x].ab":{},"team/xa":{},"base":{},"base arg":{},"other":{}}}"#,
    );
    disabled(
        &c,
        LOCAL,
        &[
            "providers.team/[x].ab",
            "providers.team/xa",
            "providers.other",
        ],
        HOME,
    );
    check(
        &c,
        LOCAL,
        &[
            "providers.team/[x].a",
            "providers.base",
            "providers.base arg",
        ],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn websearch_and_providers_have_separate_actions() {
    let policy = r#"{"policies":[{"action":"websearch.use","resource":"*","effect":"deny"},{"action":"provider.use","resource":"blocked","effect":"deny"}]}"#;
    let c = layers(
        policy,
        r#"{"providers":{"exa":{},"blocked":{}},"websearch":{"provider":"exa"}}"#,
    );
    disabled(
        &c,
        LOCAL,
        &["websearch.provider", "providers.blocked"],
        HOME,
    );
    check(&c, LOCAL, &["providers.exa"], Selected, DeclaredHere, None);
    for (doc, name) in [
        (r#"{"websearch":false}"#, "websearch"),
        (
            r#"{"websearch":{"provider":"random"}}"#,
            "websearch.provider",
        ),
    ] {
        check(
            &layers(policy, doc),
            LOCAL,
            &[name],
            Selected,
            DeclaredHere,
            None,
        );
    }
}

#[test]
fn integration_rules_compare_bare_ids_and_possible_accounts() {
    let local = r#"{"providers":{"anthropic":{},"other":{}},"websearch":{"provider":"anthropic"},"mcp":{"servers":{"ok":{"type":"local","command":["ok"]}}},"plugins":["safe"]}"#;
    for (pattern, state, reason) in [
        ("*", Disabled, SwitchedOff),
        ("anthro*", Disabled, SwitchedOff),
        ("anthropic#org_1", Unconfirmed, RuntimeRequired),
        ("anthro*#org_1", Unconfirmed, RuntimeRequired),
        ("anthro?west", Unconfirmed, RuntimeRequired),
        ("anthropic", Unconfirmed, RuntimeRequired),
        ("anthropic#*", Unconfirmed, RuntimeRequired),
    ] {
        let c = layers(
            &format!(
                r#"{{"policies":[{{"action":"integration.use","resource":"{pattern}","effect":"deny"}}]}}"#
            ),
            local,
        );
        check(
            &c,
            LOCAL,
            &["providers.anthropic", "websearch.provider"],
            state,
            reason,
            Some(HOME),
        );
        assert_eq!(fact(&c, LOCAL, "ok").state, Selected);
        assert_eq!(fact(&c, LOCAL, "safe").state, Declared);
        if pattern != "*" {
            assert_eq!(fact(&c, LOCAL, "providers.other").state, Selected);
        }
    }
    let c = layers(
        r#"{"policies":[{"action":"integration.use","resource":"anthropic","effect":"deny"},{"action":"integration.use","resource":"anthropic#*","effect":"deny"}]}"#,
        local,
    );
    disabled(
        &c,
        LOCAL,
        &["providers.anthropic", "websearch.provider"],
        HOME,
    );
}

#[test]
fn an_account_exception_only_matters_if_it_can_change_the_result() {
    let c = layers(
        r#"{"policies":[{"action":"integration.use","resource":"anthropic#org_1","effect":"allow"}]}"#,
        r#"{"providers":{"anthropic":{}},"websearch":{"provider":"anthropic"},"policies":[{"action":"integration.use","effect":"deny","resource":"*"},{"action":"websearch.use","effect":"deny","resource":"anthropic"}]}"#,
    );
    check(
        &c,
        LOCAL,
        &["providers.anthropic"],
        Unconfirmed,
        RuntimeRequired,
        Some(HOME),
    );
    disabled(&c, LOCAL, &["websearch.provider"], LOCAL);
    let c = layers(
        r#"{"policies":[{"action":"integration.use","resource":"anthropic#*","effect":"allow"}]}"#,
        r#"{"providers":{"anthropic":{}},"policies":[{"action":"integration.use","resource":"anthropic#org_1","effect":"deny"}]}"#,
    );
    check(
        &c,
        LOCAL,
        &["providers.anthropic"],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn variables_only_affect_decisions_they_can_change() {
    let c = layers(
        r#"{"policies":[
        {"action":"provider.use","effect":"deny","resource":"org-{env:NAME}"},
        {"action":"provider.use","effect":"{file:effect}","resource":"dynamic"},
        {"action":"{env:ACTION}","effect":"deny","resource":"unknown"},
        {"action":"provider.use","effect":"allow","resource":"org-safe"},
        {"action":"provider.use","effect":"allow","resource":"{file:allow}-only"}
    ]}"#,
        r#"{"providers":{"org-a":{},"org-safe":{},"unknown":{},"dynamic":{},"team-only":{},"plain":{}}}"#,
    );
    check(
        &c,
        LOCAL,
        &["providers.org-a", "providers.dynamic", "providers.unknown"],
        Unconfirmed,
        RuntimeRequired,
        Some(HOME),
    );
    check(
        &c,
        LOCAL,
        &[
            "providers.org-safe",
            "providers.team-only",
            "providers.plain",
        ],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn missing_authorities_only_weaken_denials_they_could_overrule() {
    let f = Fixture::new();
    f.home(&HOME[2..],r#"{"plugins":["blocked","open"],"policies":[{"action":"plugin.use","effect":"deny","resource":"blocked"}]}"#);
    f.bytes(&LOCAL[2..], &[0xff, 0x80]);
    let c = project(&f);
    disabled(&c, HOME, &["blocked"], HOME);
    f.system(&MANAGED[1..], "not a plist");
    let c = project(&f);
    check(
        &c,
        HOME,
        &["blocked"],
        Unconfirmed,
        IncompleteSource,
        Some(MANAGED),
    );
    check(&c, HOME, &["open"], Declared, LoadingNotChecked, None);
}

#[test]
fn local_plugins_match_the_absolute_file_or_directory_and_resolve_configured_paths() {
    let f = Fixture::new();
    let script = f.home(".config/opencode/plugins/one.ts", "test");
    f.home(".config/opencode/plugins/two/package.json", "{}");
    f.home(".config/opencode/plugin/plain/server.js", "test");
    let root = script.parent().unwrap().parent().unwrap();
    let uri = format!("file://{}/nested/../a%20b", root.display());
    let policies = [
        "plugins/one.ts",
        "plugins/two",
        "plugin/plain",
        "local",
        "a b",
    ]
    .map(|s| serde_json::json!({"action":"plugin.use","resource":root.join(s),"effect":"deny"}));
    f.home(&HOME[2..],&serde_json::json!({"plugins":["./nested/../local","../opencode/local",uri],"policies":policies}).to_string());
    let c = personal(&f);
    for (file, key) in [
        ("plugins/one.ts", "one.ts"),
        ("plugins/two/package.json", "two"),
        ("plugin/plain/server.js", "plain"),
    ] {
        disabled(&c, &format!("{GLOBAL}/{file}"), &[key], HOME);
    }
    disabled(
        &c,
        HOME,
        &["./nested/../local", "../opencode/local", &uri],
        HOME,
    );
}

#[test]
fn plugin_names_versions_unknown_sources_and_later_exceptions() {
    let local = r#"{"plugin":[["pkg@1",{}],"@org/one@2"],"plugins":[{"package":"version@3"},"alias@npm:real@1","owner/git","https://example.invalid/p.tgz","unrelated"]}"#;
    let c = layers(
        r#"{"policies":[{"action":"plugin.use","effect":"deny","resource":"pkg"},{"action":"plugin.use","effect":"deny","resource":"@org/one"},{"action":"plugin.use","effect":"deny","resource":"version@3"},{"action":"plugin.use","effect":"deny","resource":"alias@*"},{"action":"plugin.use","effect":"deny","resource":"owner/*"},{"action":"plugin.use","effect":"deny","resource":"https://*"}]}"#,
        local,
    );
    disabled(
        &c,
        LOCAL,
        &[
            "pkg@1",
            "@org/one@2",
            "version@3",
            "alias@npm:real@1",
            "owner/git",
            "https://example.invalid/p.tgz",
        ],
        HOME,
    );
    check(&c, LOCAL, &["unrelated"], Declared, LoadingNotChecked, None);
    for rule in ["github:owner/git", "*"] {
        let c = layers(
            &format!(
                r#"{{"policies":[{{"action":"plugin.use","effect":"deny","resource":"*"}},{{"action":"plugin.use","effect":"allow","resource":"{rule}"}}]}}"#
            ),
            local,
        );
        check(
            &c,
            LOCAL,
            &[
                "alias@npm:real@1",
                "owner/git",
                "https://example.invalid/p.tgz",
            ],
            Declared,
            LoadingNotChecked,
            None,
        );
        if rule != "*" {
            disabled(&c, LOCAL, &["pkg@1"], HOME);
        }
    }
}

#[test]
fn plugin_selectors_terminal_plugins_and_runtime_actions_are_not_filtered() {
    let f = Fixture::new();
    f.home(&HOME[2..],r#"{"plugins":["-pkg","*","tools.*","opencode.example","pkg"],"providers":{"demo":{}},
    "policies":[{"action":"plugin.use","resource":"*","effect":"deny"},{"action":"integration.connect","resource":"*","effect":"deny"},{"action":"tool.use","resource":"*","effect":"deny"},{"action":"experimental.tool.auto","resource":"*","effect":"deny"}]}"#);
    let cli = "~/.config/opencode/cli.json";
    f.home(&cli[2..], r#"{"plugins":["terminal"]}"#);
    let c = personal(&f);
    disabled(&c, HOME, &["pkg"], HOME);
    check(
        &c,
        HOME,
        &["-pkg", "*", "tools.*", "opencode.example"],
        Declared,
        LoadingNotChecked,
        None,
    );
    check(&c, cli, &["terminal"], Declared, LoadingNotChecked, None);
    assert_eq!(fact(&c, HOME, "providers.demo").state, Selected);
}

#[test]
fn v1_skips_policy_evaluation() {
    let f = Fixture::new();
    f.system("opt/homebrew/Cellar/opencode/1.2.3/receipt", "");
    f.home(&HOME[2..],r#"{"plugins":["pkg"],"mcp":{"docs":{"type":"local","command":["test"]}},"policies":[{"action":"plugin.use","resource":"*","effect":"deny"},{"action":"mcp.use","resource":"*","effect":"deny"}]}"#);
    let c = personal(&f);
    assert_eq!(fact(&c, HOME, "pkg").state, Declared);
    assert_eq!(fact(&c, HOME, "docs").state, Selected);
}

#[test]
fn only_the_exempt_console_provider_needs_account_confirmation() {
    let c = layers(
        r#"{"policies":[
            {"action":"integration.use","resource":"*","effect":"deny"},
            {"action":"integration.use","resource":"opencode#org_1","effect":"allow"}
        ]}"#,
        r#"{"providers":{"opencode":{},"anthropic":{},"other":{}}}"#,
    );
    check(
        &c,
        LOCAL,
        &["providers.opencode"],
        Unconfirmed,
        RuntimeRequired,
        Some(HOME),
    );
    disabled(&c, LOCAL, &["providers.anthropic", "providers.other"], HOME);
}

#[test]
fn resource_variables_keep_the_written_action() {
    let f = Fixture::new();
    f.home(
        &HOME[2..],
        r#"{"policies":[
        {"action":"integration.use","resource":"{env:KIND}:sample","effect":"deny"},
        {"action":"mcp.use","resource":"docs","effect":"deny"},
        {"action":"skill.use","resource":"other","effect":"deny"}
    ]}"#,
    );
    f.home(&LOCAL[2..],r#"{"mcp":{"servers":{"sample":{"type":"local","command":["test"]},"docs":{"type":"local","command":["test"]}}},"plugins":["sample@2","unrelated"]}"#);
    f.home(
        "repo/.opencode/skills/sample/SKILL.md",
        "---\nname: sample\n---\nbody",
    );
    f.home(
        "repo/.opencode/skills/other/SKILL.md",
        "---\nname: other\n---\nbody",
    );
    let c = project(&f);
    check(&c, LOCAL, &["sample"], Selected, DeclaredHere, None);
    check(
        &c,
        "~/repo/.opencode/skills/sample/SKILL.md",
        &["sample"],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        LOCAL,
        &["sample@2", "unrelated"],
        Declared,
        LoadingNotChecked,
        None,
    );
    disabled(&c, LOCAL, &["docs"], HOME);
    disabled(
        &c,
        "~/repo/.opencode/skills/other/SKILL.md",
        &["other"],
        HOME,
    );
}

#[test]
fn an_unreadable_global_file_does_not_challenge_an_allowed_project_resource() {
    let f = Fixture::new();
    f.bytes(&HOME[2..], &[0xff, 0x80]);
    f.home(
        &LOCAL[2..],
        r#"{"providers":{"ok":{},"blocked":{}},"disabled_providers":["blocked"]}"#,
    );
    let c = project(&f);
    check(
        &c,
        LOCAL,
        &["providers.blocked"],
        Unconfirmed,
        IncompleteSource,
        Some(HOME),
    );
    check(&c, LOCAL, &["providers.ok"], Selected, DeclaredHere, None);
}

//! The built-in agent's personal, plugin bundle, and project settings.
use super::*;

const PERSONAL: &str = "~/.openclaw/agents/main/agent/settings.json";
const PROJECT: &str = "~/.openclaw/workspace/.openclaw/settings.json";
const BUNDLE: &str = "~/.openclaw/extensions/pack/settings.json";

/// Writes three settings layers, skipping empty layers.
fn layers(f: &Fixture, personal: &str, bundle: &str, project: &str) {
    if !bundle.is_empty() {
        f.home(
            ".openclaw/extensions/pack/.claude-plugin/plugin.json",
            r#"{"name":"pack"}"#,
        );
    }
    for (path, text) in [(PERSONAL, personal), (BUNDLE, bundle), (PROJECT, project)] {
        if !text.is_empty() {
            f.home(&path[2..], text);
        }
    }
}

fn overridden(by: &str) -> (&str, &str, Option<&str>) {
    ("Overridden", "Higher priority", Some(by))
}

fn chosen(over: &str) -> (&str, &str, Option<&str>) {
    ("Selected", "Higher priority", Some(over))
}

fn missing(c: &Reported, path: &str) -> bool {
    c.files.iter().all(|file| file.path != path)
}

#[test]
fn later_layers_replace_single_values_and_merge_objects() {
    let f = Fixture::new();
    layers(
        &f,
        r#"{"transport":"sse","steeringMode":"all","thinkingBudgets":{"low":1},"retry":{"provider":{"maxRetries":1,"timeoutMs":5}}}"#,
        r#"{"transport":"auto","thinkingBudgets":{"high":2}}"#,
        r#"{"transport":"websocket","retry":{"provider":{"maxRetries":3}}}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(
        fact(&c, PERSONAL, "transport").category.key(),
        "Agent settings"
    );
    assert_eq!(result(&c, PERSONAL, "transport"), overridden(PROJECT));
    assert_eq!(result(&c, BUNDLE, "transport"), overridden(PROJECT));
    assert_eq!(result(&c, PROJECT, "transport"), chosen(BUNDLE));
    assert_eq!(result(&c, PERSONAL, "steeringMode"), HERE);
    assert_eq!(
        result(&c, PERSONAL, "retry.provider.maxRetries"),
        overridden(PROJECT)
    );
    assert_eq!(result(&c, PERSONAL, "retry.provider.timeoutMs"), HERE);
    assert_eq!(
        result(&c, PERSONAL, "thinkingBudgets"),
        ("Selected", "Merged", Some(BUNDLE))
    );
    assert_eq!(
        result(&c, BUNDLE, "thinkingBudgets"),
        ("Selected", "Merged", Some(PERSONAL))
    );
}

#[test]
fn an_empty_value_removes_everything_below_it() {
    let f = Fixture::new();
    layers(
        &f,
        r#"{"transport":"sse","compaction":{"reserveTokens":30000}}"#,
        "",
        r#"{"transport":null,"compaction":null}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, PERSONAL, "transport"), overridden(PROJECT));
    assert_eq!(
        result(&c, PERSONAL, "compaction.reserveTokens"),
        overridden(PROJECT)
    );
}

#[test]
fn keys_nothing_reads_are_not_in_effect() {
    let f = Fixture::new();
    layers(
        &f,
        r#"{"theme":"dark","retry":{"enabled":true,"maxRetries":2},"madeUp":1}"#,
        r#"{"shellPath":"/bin/sh","mcpServers":{"docs":{"command":"lookup"}}}"#,
        r#"{"shellCommandPrefix":"x","images":{"blockImages":true,"autoResize":true}}"#,
    );
    let config = "{agents:{defaults:{embeddedAgent:{projectSettingsPolicy:'trusted'}}}}";
    let c = with_config(&f, config);
    for (path, key) in [
        (PERSONAL, "theme"),
        (PERSONAL, "retry.enabled"),
        (PERSONAL, "retry.maxRetries"),
        (BUNDLE, "shellPath"),
        (BUNDLE, "mcpServers"),
        (PROJECT, "shellCommandPrefix"),
        (PROJECT, "images.autoResize"),
    ] {
        assert_eq!(state(&c, path, key), "Disabled / Not read", "{key}");
    }
    assert_eq!(result(&c, PROJECT, "images.blockImages"), HERE);
    assert_eq!(
        result(&c, PERSONAL, "madeUp"),
        ("Declared", "Loading not checked", None)
    );
}

#[test]
fn the_main_configuration_can_ignore_project_settings_and_owns_compaction() {
    let f = Fixture::new();
    layers(
        &f,
        r#"{"transport":"sse","compaction":{"enabled":true,"keepRecentTokens":9,"reserveTokens":30000}}"#,
        "",
        r#"{"transport":"websocket"}"#,
    );
    let c = with_config(
        &f,
        "{agents:{defaults:{embeddedAgent:{projectSettingsPolicy:'ignore'},compaction:{enabled:false,keepRecentTokens:5000}}}}",
    );
    assert_eq!(result(&c, PERSONAL, "transport"), HERE);
    assert_eq!(
        result(&c, PROJECT, "transport"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    assert_eq!(
        result(&c, PERSONAL, "compaction.enabled"),
        overridden(CONFIG)
    );
    assert_eq!(
        result(&c, PERSONAL, "compaction.keepRecentTokens"),
        overridden(CONFIG)
    );
    assert_eq!(result(&c, PERSONAL, "compaction.reserveTokens"), HERE);
}

#[test]
fn retired_forms_stop_the_whole_session() {
    for (retired, name) in [
        (r#""queueMode":"all""#, "queueMode"),
        (r#""websockets":true"#, "websockets"),
        (r#""skills":{"customDirectories":[]}"#, "skills"),
        (r#""retry":{"maxDelayMs":1}"#, "retry.maxDelayMs"),
    ] {
        let text = format!(r#"{{"steeringMode":"all",{retired}}}"#);
        let others = r#"{"transport":"sse"}"#;
        for (at, [personal, bundle, project]) in [
            (PERSONAL, [&*text, others, others]),
            (BUNDLE, [others, &text, others]),
            (PROJECT, [others, others, &text]),
        ] {
            let f = Fixture::new();
            layers(&f, personal, bundle, project);
            let c = with_config(&f, "{}");
            let refused = ("Disabled", "Invalid sibling", Some(at));
            for path in [PERSONAL, BUNDLE, PROJECT] {
                if path == at {
                    assert_eq!(
                        state(&c, path, name),
                        "Invalid / Invalid declaration",
                        "{at} {name}"
                    );
                    assert_eq!(result(&c, path, "steeringMode"), refused, "{at} {name}");
                } else {
                    assert_eq!(result(&c, path, "transport"), refused, "{at} {name}");
                }
            }
        }
    }
    let f = Fixture::new();
    layers(
        &f,
        "",
        r#"{"queueMode":"all","skills":{}}"#,
        r#"{"skills":["one"],"steeringMode":"all"}"#,
    );
    f.home(
        ".openclaw/extensions/rest/.claude-plugin/plugin.json",
        r#"{"name":"rest"}"#,
    );
    f.home(
        ".openclaw/extensions/rest/settings.json",
        r#"{"queueMode":null}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, PROJECT, "steeringMode"), HERE);
}

#[test]
fn unreadable_text_counts_as_no_settings() {
    let f = Fixture::new();
    layers(&f, "{transport:'sse'}", "", "");
    f.home(&PROJECT[2..], r#"{"transport":"sse"}"#);
    let c = with_config(&f, "{}");
    assert_eq!(
        result(&c, PERSONAL, "settings.json"),
        ("Invalid", "Malformed file", None)
    );
    assert_eq!(result(&c, PROJECT, "transport"), HERE);
    f.home(&PERSONAL[2..], "[]");
    let c = with_config(&f, "{}");
    assert_eq!(
        result(&c, PERSONAL, "settings.json"),
        ("Invalid", "Malformed file", None)
    );
    f.home(&PERSONAL[2..], "");
    let c = with_config(&f, "{}");
    assert_eq!(
        result(&c, PERSONAL, "settings.json"),
        ("Disabled", "Empty", None)
    );
}

#[test]
fn a_workspace_link_leading_outside_leaves_the_result_open() {
    let f = Fixture::new();
    f.home(&PROJECT[2..], r#"{"transport":"sse"}"#);
    f.link(&f.path("missing"), &PERSONAL[2..]);
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, PROJECT, "transport"), HERE);
    let f = Fixture::new();
    f.home(&PERSONAL[2..], r#"{"transport":"sse"}"#);
    f.link(
        &f.system("srv/settings.json", r#"{"queueMode":"all"}"#),
        &PROJECT[2..],
    );
    let c = with_config(&f, "{}");
    assert_eq!(
        result(&c, PERSONAL, "transport"),
        ("Unconfirmed", "Incomplete source", Some(PROJECT))
    );
}

#[test]
fn each_agent_has_its_own_folder_and_working_directory() {
    let f = Fixture::new();
    f.home(
        ".openclaw/agents/desk/agent/settings.json",
        r#"{"transport":"sse"}"#,
    );
    f.home("agents/ops/settings.json", r#"{"transport":"auto"}"#);
    f.home(
        "work/.openclaw/settings.json",
        r#"{"transport":"websocket"}"#,
    );
    f.home(&PROJECT[2..], r#"{"steeringMode":"all"}"#);
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',defaults:{workspace:'~/.openclaw/workspace'},entries:{Desk:{workspace:'~/.openclaw/workspace'},ops:{agentDir:'~/agents/ops',cwd:'~/work'}}}}",
    );
    let desk = "~/.openclaw/agents/desk/agent/settings.json";
    assert_eq!(result(&c, desk, "transport"), HERE);
    assert_eq!(result(&c, PROJECT, "steeringMode"), HERE);
    assert_eq!(
        result(&c, "~/agents/ops/settings.json", "transport"),
        overridden("~/work/.openclaw/settings.json")
    );
    assert_eq!(
        result(&c, "~/work/.openclaw/settings.json", "transport"),
        chosen("~/agents/ops/settings.json")
    );
    assert!(missing(&c, PERSONAL));
}

#[test]
fn agents_that_disagree_leave_a_shared_file_unconfirmed() {
    let f = Fixture::new();
    f.home("shared/.openclaw/settings.json", r#"{"transport":"sse"}"#);
    f.home(
        ".openclaw/agents/a/agent/settings.json",
        r#"{"queueMode":"all"}"#,
    );
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{a:{cwd:'~/shared'},b:{cwd:'~/shared'}}}}",
    );
    assert_eq!(
        result(&c, "~/shared/.openclaw/settings.json", "transport"),
        (
            "Unconfirmed",
            "Runtime required",
            Some("~/.openclaw/agents/a/agent/settings.json")
        )
    );
}

#[test]
fn duplicate_agent_dirs_reject_the_configuration() {
    let f = Fixture::new();
    f.home("shared/settings.json", r#"{"transport":"sse"}"#);
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{a:{agentDir:'~/shared',workspace:'~/one'},b:{agentDir:'~/shared',workspace:'~/two'}}},gateway:{port:1234}}",
    );
    for id in ["a", "b"] {
        assert_eq!(state(&c, CONFIG, id), "Invalid / Invalid declaration");
    }
    assert_eq!(
        state(&c, CONFIG, "gateway.port"),
        "Disabled / Invalid sibling"
    );
    assert_eq!(
        state(&c, "~/shared/settings.json", "transport"),
        "Disabled / Invalid sibling"
    );
}

#[cfg(unix)]
#[test]
fn duplicate_agent_dirs_resolve_links_and_missing_suffixes() {
    let f = Fixture::new();
    f.home(".openclaw/agents/a/info", "a");
    f.link(&f.path(".openclaw/agents/a"), "alias");
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{a:{},b:{agentDir:'~/alias/agent'}}},gateway:{port:1234}}",
    );
    assert_eq!(
        state(&c, CONFIG, "gateway.port"),
        "Disabled / Invalid sibling"
    );
}

#[test]
fn duplicate_agent_dirs_follow_volume_case_rules() {
    let f = Fixture::new();
    f.home("team/info", "a");
    let c = with_config(
        &f,
        "{agents:{ownership:'explicit',entries:{a:{agentDir:'~/team/agent'},b:{agentDir:'~/TEAM/Agent'}}},gateway:{port:1234}}",
    );
    let expected = if f.path("TEAM/info").exists() {
        "Disabled"
    } else {
        "Selected"
    };
    assert_eq!(result(&c, CONFIG, "gateway.port").0, expected);
}

#[test]
fn one_file_in_both_places_is_read_once() {
    let f = Fixture::new();
    f.home("work/.openclaw/settings.json", r#"{"transport":"sse"}"#);
    let c = with_config(
        &f,
        "{agents:{entries:{main:{agentDir:'~/work/.openclaw',cwd:'~/work'}}}}",
    );
    assert_eq!(
        result(&c, "~/work/.openclaw/settings.json", "transport"),
        HERE
    );
}

#[test]
fn a_folder_that_cannot_be_read_leaves_the_other_layers_unconfirmed() {
    let f = Fixture::new();
    f.home(&PROJECT[2..], r#"{"transport":"sse"}"#);
    let c = with_config(
        &f,
        "{agents:{entries:{main:{agentDir:'/opt/agents/main'}}}}",
    );
    assert_eq!(
        result(&c, PROJECT, "transport"),
        ("Unconfirmed", "Incomplete source", Some(CONFIG))
    );
}

#[test]
fn a_configuration_that_stops_the_gateway_stops_these_settings_too() {
    let f = Fixture::new();
    layers(&f, r#"{"transport":"sse"}"#, "", "");
    let c = with_config(&f, "{gateway:{port:'x'}}");
    assert_eq!(
        result(&c, PERSONAL, "transport"),
        ("Disabled", "Invalid sibling", Some(CONFIG))
    );
}

#[test]
fn bundle_deletions_only_remove_bundle_settings() {
    let f = Fixture::new();
    layers(
        &f,
        r#"{"transport":"sse","retry":{"provider":{"maxRetries":4}}}"#,
        r#"{"transport":null,"retry":{"provider":{"maxRetries":null}}}"#,
        "",
    );
    let c = with_config(&f, "{}");
    for key in ["transport", "retry.provider.maxRetries"] {
        assert_eq!(result(&c, PERSONAL, key), HERE);
        assert_eq!(result(&c, BUNDLE, key).0, "Disabled");
    }
    layers(&f, r#"{"transport":"sse"}"#, r#"{"transport":"auto"}"#, "");
    f.home(
        ".openclaw/extensions/rest/.claude-plugin/plugin.json",
        r#"{"name":"rest"}"#,
    );
    f.home(
        ".openclaw/extensions/rest/settings.json",
        r#"{"transport":null}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, PERSONAL, "transport"), HERE);
    assert_eq!(
        result(&c, BUNDLE, "transport"),
        overridden("~/.openclaw/extensions/rest/settings.json")
    );
}

#[test]
fn personal_settings_survive_ignoring_the_same_project_file() {
    let f = Fixture::new();
    f.home("work/.openclaw/settings.json", r#"{"transport":"sse"}"#);
    let c = with_config(
        &f,
        "{agents:{defaults:{embeddedAgent:{projectSettingsPolicy:'ignore'}},entries:{main:{agentDir:'~/work/.openclaw',cwd:'~/work'}}}}",
    );
    assert_eq!(
        result(&c, "~/work/.openclaw/settings.json", "transport"),
        HERE
    );
}

#[test]
fn project_reapplies_personal_file_after_bundles() {
    let f = Fixture::new();
    layers(&f, "", r#"{"transport":"websocket"}"#, "");
    f.home("work/.openclaw/settings.json", r#"{"transport":"sse"}"#);
    let c = with_config(
        &f,
        "{agents:{entries:{main:{agentDir:'~/work/.openclaw',cwd:'~/work'}}}}",
    );
    assert_eq!(
        result(&c, "~/work/.openclaw/settings.json", "transport"),
        chosen(BUNDLE)
    );
    assert_eq!(
        result(&c, BUNDLE, "transport"),
        overridden("~/work/.openclaw/settings.json")
    );
}

#[test]
fn a_binding_can_reference_another_agent_directory() {
    let f = Fixture::new();
    for (binding, expected) in [
        ("", "Selected"),
        (
            "bindings:[{agentId:'work',match:{channel:'discord'}}],",
            "Selected",
        ),
        (
            "bindings:[{agentId:'main',match:{channel:'discord'}}],",
            "Disabled",
        ),
    ] {
        let c = with_config(
            &f,
            &format!(
                "{{{binding}agents:{{entries:{{work:{{agentDir:'~/.openclaw/agents/main/agent'}}}}}},gateway:{{port:1234}}}}"
            ),
        );
        assert_eq!(result(&c, CONFIG, "gateway.port").0, expected, "{binding}");
    }
}

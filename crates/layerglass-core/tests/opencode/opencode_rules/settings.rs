use super::*;
use layerglass_core::model::declaration::{Reason::*, State::*};

const HOME: &str = "~/.config/opencode/opencode.json";
const LOCAL: &str = "~/repo/opencode.json";
const SECOND: &str = "~/.config/opencode/opencode.jsonc";

fn layers(global: &str, local: &str) -> Reported {
    let f = Fixture::new();
    f.home(&HOME[2..], global);
    f.home(&LOCAL[2..], local);
    project(&f)
}

fn check(
    c: &Reported,
    file: &str,
    names: &[&str],
    state: State,
    reason: Reason,
    other: Option<&str>,
) {
    for name in names {
        assert_eq!(
            result(c, file, name),
            (state.key(), reason.key(), other),
            "{file} {name}"
        );
    }
}

#[test]
fn latest_document_replaces_all_fields_of_atomic_settings() {
    let global = r#"{"model":"p/one","default_agent":"test","shell":"a","automations":true,"timezone":"UTC","snapshots":true,"websearch":{"provider":"random"},"warming":{"duration":"5 minutes"},"tool_output":{"max_bytes":200,"max_lines":20}}"#;
    let local = r#"{"model":{"providerID":"p","model":"two"},"default_agent":"a","shell":"b","automations":false,"timezone":"GMT","snapshots":false,"websearch":false,"warming":{"interval":"auto"},"tool_output":{"max_lines":10}}"#;
    let c = layers(global, local);
    let keys = &[
        "model",
        "default_agent",
        "shell",
        "automations",
        "timezone",
        "snapshots",
        "tool_output.max_lines",
    ];
    check(&c, HOME, keys, Overridden, HigherPriority, Some(LOCAL));
    check(&c, LOCAL, keys, Selected, HigherPriority, Some(HOME));
    check(
        &c,
        HOME,
        &[
            "websearch.provider",
            "warming.duration",
            "tool_output.max_bytes",
        ],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["websearch", "warming.interval"],
        Selected,
        HigherPriority,
        Some(HOME),
    );
}

#[test]
fn fields_merge_independently() {
    let global = r#"{"media":{"image":{"auto_resize":true,"max_width":1}},"compaction":{"keep":{"tokens":5},"buffer":4,"background":true,"auto":false},"mcp":{"timeout":{"startup":100,"execution":200}},"worktree":{"directory":"a"}}"#;
    let local = r#"{"media":{"image":{"max_width":2}},"compaction":{"buffer":"12.5%","auto":true},"mcp":{"timeout":{"execution":300}},"worktree":{"directory":"b"}}"#;
    let c = layers(global, local);
    let keys = &[
        "media.image.max_width",
        "compaction.buffer",
        "compaction.auto",
        "mcp.timeout.execution",
        "worktree.directory",
    ];
    check(&c, HOME, keys, Overridden, HigherPriority, Some(LOCAL));
    check(&c, LOCAL, keys, Selected, HigherPriority, Some(HOME));
    check(
        &c,
        HOME,
        &[
            "media.image.auto_resize",
            "compaction.keep.tokens",
            "compaction.background",
            "mcp.timeout.startup",
        ],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn providers_merge_across_files_but_new_spelling_wins_in_one_file() {
    let c = layers(
        r#"{"provider":{"azure-cognitive-services":{},"google-vertex-anthropic":{},"demo":{}},"providers":{"azure":{},"demo":{"name":"sample"}}}"#,
        r#"{"providers":{"demo":{"env":["DEMO"]},"google-vertex":{}}}"#,
    );
    check(
        &c,
        HOME,
        &["provider.azure-cognitive-services"],
        Overridden,
        HigherPriority,
        Some(HOME),
    );
    check(
        &c,
        HOME,
        &["provider.google-vertex-anthropic"],
        Selected,
        Merged,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["providers.demo", "providers.google-vertex"],
        Selected,
        Merged,
        Some(HOME),
    );
    let rows: Vec<_> = c
        .items
        .iter()
        .filter(|i| matches!(i.name.as_str(), "provider.demo" | "providers.demo"))
        .map(|i| declaration(i).state)
        .collect();
    assert_eq!(rows, [Overridden, Selected, Selected]);
    assert_eq!(c.listed("Providers").len(), 7);
    for (name, pattern) in [
        ("providers.demo", "providers.<name>"),
        ("provider.demo", "provider.<name>"),
    ] {
        let Some(layerglass_core::model::declaration::Content::Setting(value)) =
            &fact(&c, HOME, name).content
        else {
            panic!("{name}")
        };
        assert_eq!(value.doc_key.as_deref(), Some(pattern));
    }
}

#[test]
fn references_and_identities_replace_by_name() {
    let c = layers(
        r#"{"reference":{"docs":"./old","a,b":"./bad"},"references":{"docs":"./docs"},"identities":{"id":{"type":"command","name":"a","command":["a"]}}}"#,
        r#"{"references":{"docs":{"path":"./new"}},"identities":{"id":{"type":"command","name":"b","command":["b"]}}}"#,
    );
    check(
        &c,
        HOME,
        &["reference.docs"],
        Overridden,
        HigherPriority,
        Some(HOME),
    );
    check(
        &c,
        HOME,
        &["references.docs", "identities.id"],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["references.docs", "identities.id"],
        Selected,
        HigherPriority,
        Some(HOME),
    );
    assert!(
        c.items
            .iter()
            .any(|i| declaration(i).reason == InvalidDeclaration)
    );
}

#[test]
fn formatter_booleans_reset_the_table_and_an_object_starts_again() {
    let f = Fixture::new();
    f.home(&HOME[2..], r#"{"formatter":{"a":{},"b":{}}}"#);
    f.home(&SECOND[2..], r#"{"formatter":false}"#);
    f.home(&LOCAL[2..], r#"{"formatter":{"a":{}}}"#);
    let c = project(&f);
    check(
        &c,
        HOME,
        &["formatter.a", "formatter.b"],
        Overridden,
        HigherPriority,
        Some(SECOND),
    );
    check(
        &c,
        SECOND,
        &["formatter"],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["formatter.a"],
        Selected,
        HigherPriority,
        Some(SECOND),
    );
}

#[test]
fn formatter_switch_applies_to_every_merged_entry_until_explicitly_reset() {
    let f = Fixture::new();
    f.home(&HOME[2..], r#"{"formatter":{"fmt":{"command":["fmt"]}}}"#);
    f.home(&SECOND[2..], r#"{"formatter":{"fmt":{"disabled":true}}}"#);
    f.home(
        &LOCAL[2..],
        r#"{"formatter":{"fmt":{"extensions":["rs"]}}}"#,
    );
    let c = project(&f);
    for path in [HOME, LOCAL] {
        check(
            &c,
            path,
            &["formatter.fmt"],
            Disabled,
            SwitchedOff,
            Some(SECOND),
        );
    }
    check(&c, SECOND, &["formatter.fmt"], Disabled, DeclaredHere, None);
    f.home(&LOCAL[2..], r#"{"formatter":{"fmt":{"disabled":false}}}"#);
    let c = project(&f);
    check(&c, HOME, &["formatter.fmt"], Selected, Merged, Some(SECOND));
    check(
        &c,
        LOCAL,
        &["formatter.fmt"],
        Selected,
        Merged,
        Some(SECOND),
    );
}

#[test]
fn lists_and_legacy_permissions_and_policies_accumulate() {
    let c = layers(
        r#"{"permissions":[{"action":"read","effect":"allow","resource":"*"}],"permission":{"bash":"deny"},"tools":{"write":true},"experimental":{"policies":[]},"enabled_providers":["a"],"disabled_providers":["b"],"policies":[],"watcher":{"ignore":["a"]}}"#,
        r#"{"permission":"ask","policies":[{"action":"provider.use","effect":"deny","resource":"*"}],"watcher":{"ignore":["b"]},"providers":{"demo":{}}}"#,
    );
    check(
        &c,
        HOME,
        &[
            "permissions",
            "permission.bash",
            "tools.write",
            "experimental.policies",
            "enabled_providers",
            "disabled_providers",
            "policies",
            "watcher.ignore",
        ],
        Selected,
        Merged,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["permission", "policies", "watcher.ignore"],
        Selected,
        Merged,
        Some(HOME),
    );
    check(
        &c,
        LOCAL,
        &["providers.demo"],
        Disabled,
        SwitchedOff,
        Some(HOME),
    );
}

#[test]
fn experimental_block_replaces_flags_only_if_it_normalizes() {
    for (local, replaces) in [
        (r#"{"todo":"no"}"#, false),
        (r#"{"madeUp":true}"#, false),
        (r#"{"policies":[]}"#, false),
        ("{}", true),
        (r#"{"part_rows":false}"#, true),
        (r#"{"codemode_vm":true}"#, true),
    ] {
        let c = layers(
            r#"{"experimental":{"todo":true,"part_rows":true,"subagent_depth":1}}"#,
            &format!(r#"{{"experimental":{local}}}"#),
        );
        for name in [
            "experimental.todo",
            "experimental.part_rows",
            "experimental.subagent_depth",
        ] {
            assert_eq!(
                fact(&c, HOME, name).state,
                if replaces { Overridden } else { Selected },
                "{local}"
            );
        }
    }
}

#[test]
fn experimental_fields_survive_unrelated_blocks_but_generation_objects_replace_whole() {
    let c = layers(
        r#"{"experimental":{"all_flags":true,"image_generate":true,"video_generate":{"model":"demo/a","duration":4},"machine_relays":false,"location_idle_timeout":"5 minutes","todo":true}}"#,
        r#"{"experimental":{"video_generate":{"duration":2},"machine_relays":[],"machines":true}}"#,
    );
    check(
        &c,
        HOME,
        &[
            "experimental.all_flags",
            "experimental.image_generate",
            "experimental.machine_relays",
            "experimental.location_idle_timeout",
        ],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        HOME,
        &[
            "experimental.video_generate.model",
            "experimental.video_generate.duration",
            "experimental.todo",
        ],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &[
            "experimental.video_generate.duration",
            "experimental.machines",
        ],
        Selected,
        HigherPriority,
        Some(HOME),
    );
    check(
        &c,
        LOCAL,
        &["experimental.machine_relays"],
        Disabled,
        NotRead,
        None,
    );
}

#[test]
fn updater_uses_last_valid_global_value_and_skips_variables_and_shadowed_legacy_values() {
    let f = Fixture::new();
    f.home(&HOME[2..], r#"{"autoupdate":false}"#);
    f.home(&SECOND[2..], r#"{"autoupdate":true,"update":"{env:MODE}"}"#);
    f.home(&LOCAL[2..], r#"{"update":"notify"}"#);
    f.system(
        "Library/Application Support/opencode/opencode.json",
        r#"{"update":"auto","experimental":{"machine_relays":[]}}"#,
    );
    let c = project(&f);
    check(&c, HOME, &["autoupdate"], Selected, DeclaredHere, None);
    check(
        &c,
        SECOND,
        &["autoupdate"],
        Overridden,
        HigherPriority,
        Some(SECOND),
    );
    check(&c, SECOND, &["update"], Invalid, InvalidDeclaration, None);
    check(&c, LOCAL, &["update"], Disabled, NotRead, None);
    check(
        &c,
        "/Library/Application Support/opencode/opencode.json",
        &["update"],
        Disabled,
        NotRead,
        None,
    );
    f.home(&SECOND[2..], r#"{"update":"auto"}"#);
    let c = project(&f);
    check(
        &c,
        HOME,
        &["autoupdate"],
        Overridden,
        HigherPriority,
        Some(SECOND),
    );
    check(
        &c,
        SECOND,
        &["update"],
        Selected,
        HigherPriority,
        Some(HOME),
    );
}

#[test]
fn new_spellings_override_legacy_atomic_and_compaction_fields() {
    let c = layers(
        r#"{"snapshots":true,"snapshot":false,"share":"auto","autoshare":true,"attachment":{"image":{"max_height":100}},"media":{"image":{"max_width":200}},"compaction":{"reserved":10,"buffer":"2%","preserve_recent_tokens":1,"keep":{"tokens":2}}}"#,
        "{}",
    );
    check(
        &c,
        HOME,
        &[
            "snapshot",
            "attachment.image.max_height",
            "compaction.reserved",
            "compaction.preserve_recent_tokens",
        ],
        Overridden,
        HigherPriority,
        Some(HOME),
    );
    check(&c, HOME, &["share", "autoshare"], Disabled, NotRead, None);
    check(
        &c,
        HOME,
        &[
            "snapshots",
            "media.image.max_width",
            "compaction.buffer",
            "compaction.keep.tokens",
        ],
        Selected,
        HigherPriority,
        Some(HOME),
    );
}

#[test]
fn numeric_timeouts_and_legacy_timeouts_participate_in_each_phase() {
    let c = layers(
        r#"{"experimental":{"mcp_timeout":55},"mcp":{"timeout":80}}"#,
        r#"{"mcp":{"timeout":{"startup":1,"execution":2}}}"#,
    );
    check(
        &c,
        HOME,
        &["experimental.mcp_timeout"],
        Overridden,
        HigherPriority,
        Some(HOME),
    );
    assert_eq!(fact(&c, HOME, "mcp.timeout").state, Selected);
    check(
        &c,
        LOCAL,
        &["mcp.timeout.startup", "mcp.timeout.execution"],
        Selected,
        HigherPriority,
        Some(HOME),
    );
    let c = layers(
        r#"{"experimental":{"mcp_timeout":55},"mcp":{"timeout":{"catalog":30}}}"#,
        r#"{"mcp":{"timeout":{"execution":10}}}"#,
    );
    check(
        &c,
        HOME,
        &["experimental.mcp_timeout"],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
}

#[test]
fn title_model_accounts_for_legacy_agent_mode_and_native_entries_in_the_same_document() {
    for source in [
        r#""agent":{"title":{"model":"p/new"}}"#,
        r#""mode":{"title":{}}"#,
        r#""agents":{"title":{}}"#,
        r#""agent":{"title":{"disable":true}}"#,
    ] {
        let c = layers(&format!(r#"{{"small_model":"p/old",{source}}}"#), "{}");
        check(
            &c,
            HOME,
            &["small_model"],
            Overridden,
            HigherPriority,
            Some(HOME),
        );
    }
    let c = layers(
        r#"{"small_model":"p/old","agent":{"title":{"description":"name"}}}"#,
        r#"{"agents":{"title":{"model":"bad"}}}"#,
    );
    check(&c, HOME, &["small_model"], Selected, DeclaredHere, None);
    check(&c, LOCAL, &["title"], Invalid, InvalidDeclaration, None);
}

#[test]
fn later_title_model_replaces_small_model_but_description_does_not() {
    let c = layers(
        r#"{"small_model":"p/old"}"#,
        r#"{"agents":{"title":{"model":"p/new"}}}"#,
    );
    check(
        &c,
        HOME,
        &["small_model"],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
    assert!(c.items.iter().all(|item| item.name != "agents.title.model"));
    let c = layers(
        r#"{"small_model":"p/old"}"#,
        r#"{"agents":{"title":{"description":"name"}}}"#,
    );
    check(&c, HOME, &["small_model"], Selected, DeclaredHere, None);
    let c = layers(r#"{"small_model":"invalid"}"#, "{}");
    check(
        &c,
        HOME,
        &["small_model"],
        Invalid,
        InvalidDeclaration,
        None,
    );
}

#[test]
fn markdown_title_model_replaces_small_model() {
    let f = Fixture::new();
    f.home(&HOME[2..], r#"{"small_model":"p/old"}"#);
    f.home(
        "repo/.opencode/agents/title.md",
        "---\nmodel: p/new\n---\nbody",
    );
    let c = project(&f);
    check(
        &c,
        HOME,
        &["small_model"],
        Overridden,
        HigherPriority,
        Some("~/repo/.opencode/agents/title.md"),
    );
}

#[test]
fn disabling_title_clears_the_earlier_model_even_if_title_returns() {
    let c = layers(
        r#"{"small_model":"p/old"}"#,
        r#"{"agents":{"title":{"disabled":true}}}"#,
    );
    check(
        &c,
        HOME,
        &["small_model"],
        Overridden,
        HigherPriority,
        Some(LOCAL),
    );
}

#[test]
fn bad_fields_drop_their_atomic_group_but_not_prior_files() {
    let c = layers(
        r#"{"tool_output":{"max_lines":8},"media":{"image":{"max_width":42}},"model":"p/m"}"#,
        r#"{"tool_output":{"max_lines":4,"max_bytes":0},"media":{"image":{"max_width":10,"max_height":"x"}},"model":"x","warming":{"interval":"bad","prompt":"hi"}}"#,
    );
    check(
        &c,
        HOME,
        &["tool_output.max_lines", "media.image.max_width", "model"],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        LOCAL,
        &[
            "tool_output.max_lines",
            "media.image.max_width",
            "warming.prompt",
        ],
        Disabled,
        InvalidSibling,
        None,
    );
    check(
        &c,
        LOCAL,
        &[
            "tool_output.max_bytes",
            "media.image.max_height",
            "model",
            "warming.interval",
        ],
        Invalid,
        InvalidDeclaration,
        None,
    );
}

#[test]
fn invalid_leaves_and_list_members_leave_siblings_usable() {
    let c = layers(
        r#"{"mcp":{"timeout":{"startup":9}},"compaction":{"buffer":10},"providers":{"demo":{}}}"#,
        r#"{
    "mcp":{"timeout":{"startup":0,"catalog":2}},
    "compaction":{"buffer":"100%","auto":false},
    "experimental":{"todo":1,"machines":true,"policies":[{},{"action":"mcp.use","resource":"*","effect":"deny"}]},
    "providers":{"demo":{"env":1},"other":{}},
    "permissions":[{"action":"x","effect":"allow","resource":"*"},3],
    "policies":[{},{"action":"skill.use","resource":"demo","effect":"deny"}],
    "enabled_providers":["ok",false],"disabled_providers":[true,"ok"],
    "watcher":{"ignore":["abc",
    4]}
    }"#,
    );
    check(
        &c,
        HOME,
        &["mcp.timeout.startup", "compaction.buffer"],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        LOCAL,
        &[
            "mcp.timeout.startup",
            "compaction.buffer",
            "experimental.todo",
            "providers.demo",
        ],
        Invalid,
        InvalidDeclaration,
        None,
    );
    check(
        &c,
        LOCAL,
        &[
            "mcp.timeout.catalog",
            "compaction.auto",
            "experimental.machines",
        ],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        HOME,
        &["providers.demo"],
        Disabled,
        SwitchedOff,
        Some(LOCAL),
    );
    check(
        &c,
        LOCAL,
        &["providers.other"],
        Disabled,
        SwitchedOff,
        Some(LOCAL),
    );
    for name in [
        "permissions",
        "policies",
        "experimental.policies",
        "enabled_providers",
        "disabled_providers",
        "watcher.ignore",
    ] {
        assert!(
            c.items
                .iter()
                .any(|i| i.name == name && declaration(i).state == Selected),
            "{name}"
        );
    }
    let errors: Vec<_> = c
        .items
        .iter()
        .filter(|i| declaration(i).state == Invalid)
        .collect();
    assert_eq!(errors.len(), 10);
    assert!(errors.iter().any(|i| i.lines.unwrap().from == 10));
}

#[test]
fn unknown_timeout_fields_require_a_known_phase_but_empty_object_is_ignored() {
    for (value, state) in [(r#"{"unknown":2}"#, Invalid), ("{}", Declared)] {
        let c = layers(
            r#"{"mcp":{"timeout":1}}"#,
            &format!(r#"{{"mcp":{{"timeout":{value}}}}}"#),
        );
        check(&c, HOME, &["mcp.timeout"], Selected, DeclaredHere, None);
        assert_eq!(fact(&c, LOCAL, "mcp.timeout").state, state);
    }
}

#[test]
fn unused_and_unrecognized_keys_are_distinct() {
    let c = layers(
        r#"{"share":"auto","enterprise":{"url":"x"},"username":"name","lsp":{"a":{"disabled":true}},"logLevel":"debug","server":{"port":12},"theme":"x","layout":"x","subagent_depth":2,"compaction":{"tail_turns":1,"prune":true},"experimental":{"automations":true,"schedules":true,"disable_paste_summary":true,"batch_tool":true,"openTelemetry":true,"primary_tools":[],"continue_loop_on_deny":true,"portable_shell_scanner":true,"codemode_vm":true,"session_tools":true,"opencode_api":true,"future":true},"$schema":"x","madeUp":true}"#,
        "{}",
    );
    check(
        &c,
        HOME,
        &[
            "share",
            "enterprise.url",
            "username",
            "lsp.a",
            "logLevel",
            "server.port",
            "theme",
            "layout",
            "subagent_depth",
            "compaction.tail_turns",
            "compaction.prune",
            "experimental.automations",
            "experimental.schedules",
            "experimental.disable_paste_summary",
            "experimental.batch_tool",
            "experimental.openTelemetry",
            "experimental.primary_tools",
            "experimental.continue_loop_on_deny",
            "experimental.portable_shell_scanner",
            "experimental.codemode_vm",
            "experimental.session_tools",
            "experimental.opencode_api",
        ],
        Disabled,
        NotRead,
        None,
    );
    check(
        &c,
        HOME,
        &["madeUp", "experimental.future"],
        Declared,
        LoadingNotChecked,
        None,
    );
    assert!(c.items.iter().all(|i| i.name != "$schema"));
}

#[test]
fn fixed_values_with_variables_need_runtime_and_unread_files_spare_additive_settings() {
    let f = Fixture::new();
    f.home(&HOME[2..],r#"{"shell":"x","update":"auto","permissions":[],"policies":[],"watcher":{"ignore":["x"]},"snapshots":"{env:FLAG}","model":"{file:which}"}"#);
    f.bytes(&LOCAL[2..], &[0xff, 0x00, 0x81]);
    let c = project(&f);
    check(
        &c,
        HOME,
        &["shell"],
        Unconfirmed,
        IncompleteSource,
        Some(LOCAL),
    );
    check(
        &c,
        HOME,
        &["permissions", "policies", "watcher.ignore", "update"],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        HOME,
        &["snapshots", "model"],
        Unconfirmed,
        RuntimeRequired,
        None,
    );
}

#[test]
fn plugins_and_unmatched_paths_appear_only_in_their_own_categories() {
    let c = layers(
        r#"{"plugin":["demo",["second",{}]],"plugins":[{"package":"demo3"}],"instructions":["./shared/rules.md"],"skills":["./shared/skills"]}"#,
        "{}",
    );
    check(
        &c,
        HOME,
        &["demo", "second", "demo3"],
        Declared,
        LoadingNotChecked,
        None,
    );
    assert_eq!(c.listed("Plugins").len(), 3);
    assert!(c.listed("Settings").iter().all(|(path, _)| *path != HOME));
    for name in ["./shared/rules.md", "./shared/skills"] {
        assert_eq!(fact(&c, HOME, name).state, Unconfirmed);
    }
}

#[test]
fn v1_keeps_original_comparisons_and_only_lists_other_settings() {
    let f = Fixture::new();
    f.system("opt/homebrew/Cellar/opencode/1.17.0/receipt", "");
    f.home(&HOME[2..],r#"{"model":"legacy","username":"demo","small_model":"old","providers":{"demo":{}},"tool_output":{"max_lines":"x"},"madeUp":true,"agents":{"title":{"model":"new"}}}"#);
    let c = personal(&f);
    check(
        &c,
        HOME,
        &["model", "username"],
        Selected,
        DeclaredHere,
        None,
    );
    check(
        &c,
        HOME,
        &["small_model"],
        Overridden,
        HigherPriority,
        Some(HOME),
    );
    check(
        &c,
        HOME,
        &["agents.title.model"],
        Selected,
        HigherPriority,
        Some(HOME),
    );
    check(
        &c,
        HOME,
        &["providers.demo", "tool_output.max_lines", "madeUp"],
        Declared,
        LoadingNotChecked,
        None,
    );
}

#[test]
fn invalid_new_spellings_do_not_hide_valid_legacy_values() {
    let c = layers(
        r#"{"attachment":{"image":{"max_height":9}},"media":{"image":{"max_width":0}},"snapshot":true,"snapshots":2,"compaction":{"reserved":50,"buffer":"0%"},"provider":{"ok":{}},"providers":{"ok":{"headers":{"a":1}}},"permission":{"bash":{"ls":"allow","bad":"invalid"}}}"#,
        "{}",
    );
    check(
        &c,
        HOME,
        &[
            "attachment.image.max_height",
            "snapshot",
            "compaction.reserved",
            "provider.ok",
            "permission.bash",
        ],
        Selected,
        DeclaredHere,
        None,
    );
}

#[test]
fn an_empty_formatter_object_keeps_earlier_named_fields() {
    let c = layers(
        r#"{"formatter":{"fmt":{"command":["demo"]}}}"#,
        r#"{"formatter":{}}"#,
    );
    check(&c, HOME, &["formatter.fmt"], Selected, DeclaredHere, None);
}

#[test]
fn relays_are_validated_only_at_the_server_base_and_management_layers() {
    let f = Fixture::new();
    f.home(
        &HOME[2..],
        r#"{"experimental":{"machine_relays":["https://demo.test:443"]}}"#,
    );
    f.home(
        &SECOND[2..],
        r#"{"experimental":{"machine_relays":["https://-bad.test"]}}"#,
    );
    f.home(&LOCAL[2..], r#"{"experimental":{"machine_relays":false}}"#);
    f.system(
        "Library/Application Support/opencode/opencode.json",
        r#"{"experimental":{"machine_relays":false}}"#,
    );
    let c = project(&f);
    check(
        &c,
        HOME,
        &["experimental.machine_relays"],
        Overridden,
        HigherPriority,
        Some("/Library/Application Support/opencode/opencode.json"),
    );
    check(
        &c,
        SECOND,
        &["experimental.machine_relays"],
        Invalid,
        InvalidDeclaration,
        None,
    );
    check(
        &c,
        LOCAL,
        &["experimental.machine_relays"],
        Disabled,
        NotRead,
        None,
    );
}

#[test]
fn invalid_nested_fields_discard_only_their_provider() {
    let c = layers(
        r#"{"providers":{"cost":{},"valid":{}}}"#,
        r#"{
        "providers":{
            "valid":{"compatibility":{"mediaInput":"root"},"settings":{"cache":{"ttl":"10m","warming":true}},"models":{"text":{"releaseDate":"2025-01","cost":[{"input":0,"output":0.5}],"capabilities":{"tools":true,"reasoning":{"supported":true,"effort":["low"]}}}}},
            "cost":{"models":{"m":{"cost":{"input":1}}}},
            "protocol":{"models":{"m":{"realtime":{"transports":["http"]}}}},
            "supports":{"models":{"m":{"capabilities":{"tools":"no"}}}},
            "compat":{"compatibility":{"requireReasoning":1}},
            "date":{"models":{"m":{"releaseDate":"yesterday"}}},
            "cache":{"settings":{"cache":{"ttl":"one hour"}}},
            "settings":{"models":{"m":{"settings":{"encoding":"zip"}}}}
        },
        "provider":{
            "old":{"models":{"m":{"cost":{"input":1,"output":2},"modalities":{"input":["pdf"]}}}},
            "bad":{"models":{"m":{"modalities":{"output":["file"]}}}}
        }
    }"#,
    );
    check(&c, HOME, &["providers.cost"], Selected, DeclaredHere, None);
    check(
        &c,
        LOCAL,
        &["providers.valid"],
        Selected,
        Merged,
        Some(HOME),
    );
    check(&c, LOCAL, &["provider.old"], Selected, DeclaredHere, None);
    check(
        &c,
        LOCAL,
        &[
            "providers.cost",
            "providers.protocol",
            "providers.supports",
            "providers.compat",
            "providers.date",
            "providers.cache",
            "providers.settings",
            "provider.bad",
        ],
        Invalid,
        InvalidDeclaration,
        None,
    );
}

#[test]
fn literal_paths_and_named_entries_keep_punctuation() {
    let c = layers(
        r#"{
        "instructions":["~/absent/*.md","/outside/rules.md"],
        "skills":["./@team/skills"],
        "providers":{"@demo/one":{}},
        "plugins":["@org/pkg"],
        "permission":{"*":"allow"}
    }"#,
        "{}",
    );
    for name in [
        "~/absent/*.md",
        "/outside/rules.md",
        "./@team/skills",
        "providers.@demo/one",
        "@org/pkg",
        "permission.*",
    ] {
        assert!(c.items.iter().any(|item| item.name == name), "{name}");
    }
}

#[path = "policies.rs"]
mod policies;

#[test]
fn invalid_server_fields_cannot_disable_the_previous_server() {
    for field in [
        r#""protocol":"wrong""#,
        r#""timeout":{"execution":0}"#,
        r#""pool":1"#,
        r#""cwd":false"#,
        r#""environment":{"K":false}"#,
        r#""codemode":[] "#,
    ] {
        let c = layers(
            r#"{"mcp":{"servers":{"a":{"type":"local","command":["lower"]}}}}"#,
            &format!(
                r#"{{"mcp":{{"servers":{{"a":{{"type":"local","command":["higher"],"disabled":true,{field}}}}}}}}}"#
            ),
        );
        assert_eq!(fact(&c, HOME, "a").state, Selected, "{field}");
        assert_eq!(fact(&c, LOCAL, "a").state, Invalid, "{field}");
    }
    let c = layers(
        "{}",
        r#"{"mcp":{
      "old":{"type":"remote","url":"u","oauth":{"callback_port":0}},
      "ok":{"type":"remote","url":"u","oauth":{"callbackPort":1,"callback_port":0},"pool":1},
      "servers":{
        "new":{"type":"remote","url":"u","headers":{"a":false}},
        "oauth":{"type":"remote","url":"u","oauth":{"callback_port":65536}},
        "ok2":{"type":"remote","url":"u","oauth":false,"timeout":10,"protocol":"auto"}
      }
    }}"#,
    );
    for id in ["old", "new", "oauth"] {
        assert_eq!(fact(&c, LOCAL, id).state, Invalid);
    }
    for id in ["ok", "ok2"] {
        assert_eq!(fact(&c, LOCAL, id).state, Selected);
    }
}

#[test]
fn servers_can_itself_be_a_legacy_connection() {
    let c = layers(
        r#"{"mcp":{"servers":{"servers":{"type":"local","command":["lower"]}}}}"#,
        r#"{"mcp":{"servers":{"type":"local","command":["actual"],"enabled":false}}}"#,
    );
    assert_eq!(fact(&c, HOME, "servers").state, Overridden);
    assert_eq!(fact(&c, LOCAL, "servers").state, Disabled);
    assert_eq!(c.listed("MCP").len(), 2);
}

#[test]
fn invalid_extensions_leave_valid_lower_definitions_in_place() {
    let f = Fixture::new();
    f.home(&HOME[2..],r#"{"agents":{"lint":{"system":"ok"},"audit":{"system":"ok"}},"commands":{"test":{"template":"ok"}}}"#);
    f.home(&LOCAL[2..],r#"{"agents":{"lint":{"system":false,"disabled":true},"valid":{"color":"oops"},"other":{"request":{"headers":{"a":1}}},"bad":{"permissions":[false]}},"commands":{"ok":{"template":"ok","steps":0}}}"#);
    f.home(
        "repo/.opencode/agents/audit.md",
        "---\nsteps: 0\ndisabled: true\n---\nHi",
    );
    f.home(
        "repo/.opencode/commands/test.md",
        "---\nmodel: 123\n---\nHi",
    );
    f.home(
        "repo/.opencode/agents/old.md",
        "---\nmodel: plain\ndisable: true\n---\nHi",
    );
    f.home(
        "repo/.opencode/agents/broken.md",
        "---\npermission:\n  question:\n    x: ask\n---\nHi",
    );
    f.home("repo/.opencode/agents/new.md", "---\nmodel: plain\n---\nHi");
    let c = project(&f);
    for name in ["lint", "audit", "test"] {
        assert_eq!(fact(&c, HOME, name).state, Selected, "{name}");
    }
    for name in ["lint", "other", "bad"] {
        assert_eq!(fact(&c, LOCAL, name).state, Invalid);
    }
    for name in ["valid", "ok"] {
        assert_eq!(fact(&c, LOCAL, name).state, Selected);
    }
    for (dir, name, state) in [
        ("agents", "audit", Invalid),
        ("commands", "test", Invalid),
        ("agents", "old", Disabled),
        ("agents", "broken", Invalid),
        ("agents", "new", Invalid),
    ] {
        assert_eq!(
            fact(&c, &format!("~/repo/.opencode/{dir}/{name}.md"), name).state,
            state,
            "{name}"
        );
    }
}

#[test]
fn skill_directory_keeps_its_markdown_suffix_for_policies() {
    let f = Fixture::new();
    f.home(
        &LOCAL[2..],
        r#"{"policies":[{"action":"skill.use","resource":"work.md","effect":"deny"}]}"#,
    );
    f.home("repo/.opencode/skills/work.md/SKILL.md", "Review");
    let c = project(&f);
    assert_eq!(
        fact(&c, "~/repo/.opencode/skills/work.md/SKILL.md", "work.md").state,
        Disabled
    );
}

#[test]
fn explicit_instructions_follow_defaults_even_if_already_discovered() {
    let f = Fixture::new();
    f.home(
        &LOCAL[2..],
        r#"{"instructions":["extra.md","CLAUDE.md","AGENTS.md"]}"#,
    );
    for name in ["AGENTS.md", "CLAUDE.md", "extra.md"] {
        f.home(&format!("repo/{name}"), "Text");
    }
    let c = project(&f);
    for (name, count) in [("CLAUDE.md", 1), ("extra.md", 1), ("AGENTS.md", 2)] {
        let path = format!("~/repo/{name}");
        assert_eq!(fact(&c, &path, name).state, Selected);
        let file = c.files.iter().find(|file| file.path == path).unwrap();
        assert_eq!(
            c.entries(file).filter(|item| item.name == name).count(),
            count
        );
    }
}

#[test]
fn personal_project_overlay_requires_a_known_project_id() {
    let path = "~/.config/opencode/project/demo123/opencode.json";
    for (enabled, present, cached, remote, expected) in [
        (true, true, true, false, Overridden),
        (true, true, false, false, Unconfirmed),
        (true, true, true, true, Unconfirmed),
        (false, true, true, false, Selected),
        (true, false, true, false, Selected),
    ] {
        let f = Fixture::new();
        f.home(
            &HOME[2..],
            &format!(r#"{{"experimental":{{"project_overlay":{enabled}}}}}"#),
        );
        f.home("repo/.git/HEAD", "ref: refs/heads/main");
        if cached {
            f.home("repo/.git/opencode", "demo123\n");
        }
        if remote {
            f.home(
                "repo/.git/config",
                "[remote \"origin\"]\nurl = https://example.org/dev/sample.git\n",
            );
        }
        if present {
            f.home(&path[2..], r#"{"shell":"/bin/sh"}"#);
        }
        f.home(&LOCAL[2..], r#"{"shell":"/bin/bash"}"#);
        let c = project(&f);
        assert_eq!(fact(&c, LOCAL, "shell").state, expected);
        if expected == Overridden {
            assert_eq!(fact(&c, path, "shell").state, Selected);
        } else {
            assert!(!c.files.iter().any(|f| f.path == path));
        }
    }
}

#[test]
fn unrecognized_instruction_extensions_stay_unread() {
    let f = Fixture::new();
    f.home(&LOCAL[2..], r#"{"instructions":["RULES"]}"#);
    f.home("repo/RULES", "Text");
    let c = project(&f);
    check(&c, LOCAL, &["RULES"], Unconfirmed, UnsupportedFormat, None);
    assert!(!c.files.iter().any(|f| f.path == "~/repo/RULES"));
}

#[test]
fn overlay_uses_the_flag_before_loading_itself_and_precedes_admin_settings() {
    let overlay = "~/.config/opencode/project/demo/opencode.jsonc";
    let admin = "/Library/Application Support/opencode/opencode.json";
    for enabled in [true, false] {
        let f = Fixture::new();
        f.home(&HOME[2..], r#"{"experimental":{"all_flags":true}}"#);
        f.home("repo/.git/HEAD", "ref: refs/heads/main");
        f.home("repo/.git/config", "[core]\nbare = false\n");
        f.home("repo/.git/opencode", "demo");
        f.home(&LOCAL[2..], r#"{"shell":"repo","timezone":"local"}"#);
        f.home(
            &overlay[2..],
            r#"{"experimental":{"project_overlay":false},"shell":"overlay","timezone":"personal"}"#,
        );
        let upper = if enabled {
            r#"{"shell":"admin"}"#
        } else {
            r#"{"experimental":{"project_overlay":false},"shell":"admin"}"#
        };
        f.system(&admin[1..], upper);
        let c = project(&f);
        assert_eq!(fact(&c, admin, "shell").state, Selected);
        if enabled {
            assert_eq!(fact(&c, overlay, "shell").state, Overridden);
            assert_eq!(fact(&c, overlay, "timezone").state, Selected);
        } else {
            assert_eq!(fact(&c, LOCAL, "timezone").state, Selected);
            assert!(!c.files.iter().any(|file| file.path == overlay));
        }
    }
}

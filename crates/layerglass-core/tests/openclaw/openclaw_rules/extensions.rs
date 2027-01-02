//! Hooks and plugins.
use super::*;

/// A complete hook.
fn hook(f: &Fixture, dir: &str, metadata: &str) {
    let name = dir.rsplit('/').next().unwrap();
    f.home(
        &format!("{dir}/HOOK.md"),
        &format!("---\nname: {name}\ndescription: example\nmetadata: {metadata}\n---\n"),
    );
    f.home(&format!("{dir}/handler.ts"), "export default () => {}");
}

/// Runs when a command arrives.
const EVENTS: &str = r#"{"openclaw":{"events":["command"]}}"#;

/// Creates a native plugin with an entry file and returns its manifest path.
fn plugin(f: &Fixture, dir: &str, id: &str, more: &str) -> String {
    f.home(
        &format!("{dir}/openclaw.plugin.json"),
        &format!(r#"{{"id":"{id}","configSchema":{{}}{more}}}"#),
    );
    f.home(&format!("{dir}/index.ts"), "export default {}");
    format!("~/{dir}/openclaw.plugin.json")
}

#[test]
fn hooks_load_only_after_they_are_selected() {
    let f = Fixture::new();
    hook(&f, ".openclaw/hooks/log", EVENTS);
    let path = "~/.openclaw/hooks/log/HOOK.md";
    let state = |internal: &str| {
        let c = with_config(&f, &format!("{{hooks:{{internal:{internal}}}}}"));
        let found = result(&c, path, "log");
        (found.0.to_owned(), found.1.to_owned())
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    // If the hook isn't named explicitly, check whether it was installed with a command.
    assert_eq!(state("{}"), pair("Unconfirmed", "Runtime required"));
    assert_eq!(state("{enabled:true}"), pair("Selected", "Declared here"));
    assert_eq!(
        state("{entries:{log:{}}}"),
        pair("Selected", "Declared here")
    );
    assert_eq!(
        state("{entries:{log:{enabled:false}}}"),
        pair("Disabled", "Switched off")
    );
    assert_eq!(
        state("{enabled:false,entries:{log:{}}}"),
        pair("Disabled", "Switched off")
    );
    // Once another hook is named, `enabled` no longer applies to all hooks.
    assert_eq!(
        state("{enabled:true,entries:{other:{}}}"),
        pair("Unconfirmed", "Runtime required")
    );
}

#[test]
fn a_workspace_hook_must_be_opened_and_cannot_replace_others() {
    let f = Fixture::new();
    for dir in [".openclaw/hooks/log", ".openclaw/workspace/hooks/log"] {
        hook(&f, dir, EVENTS);
    }
    hook(&f, ".openclaw/workspace/hooks/own", EVENTS);
    hook(&f, ".openclaw/workspace/hooks/boot-md", EVENTS);
    let c = with_config(&f, "{hooks:{internal:{enabled:true}}}");
    let own = "~/.openclaw/workspace/hooks/own/HOOK.md";
    assert_eq!(
        result(&c, own, "own"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    let shared = "~/.openclaw/hooks/log/HOOK.md";
    assert_eq!(
        result(&c, "~/.openclaw/workspace/hooks/log/HOOK.md", "log"),
        ("Overridden", "Higher priority", Some(shared))
    );
    assert_eq!(
        result(&c, "~/.openclaw/workspace/hooks/boot-md/HOOK.md", "boot-md"),
        ("Overridden", "Built-in first", None)
    );
    let c = with_config(&f, "{hooks:{internal:{entries:{own:{enabled:true}}}}}");
    assert_eq!(result(&c, own, "own"), HERE);
}

#[test]
fn a_hook_needs_events_and_a_handler() {
    let f = Fixture::new();
    hook(&f, ".openclaw/hooks/silent", r#"{"openclaw":{}}"#);
    f.home(
        ".openclaw/hooks/empty/HOOK.md",
        &format!("---\nname: empty\nmetadata: {EVENTS}\n---\n"),
    );
    let team = Fixture::new();
    hook(&team, "team/linked", EVENTS);
    f.link(&team.path("team/linked"), ".openclaw/hooks/linked");
    let c = with_config(&f, "{hooks:{internal:{enabled:true}}}");
    for name in ["silent", "empty"] {
        let path = format!("~/.openclaw/hooks/{name}/HOOK.md");
        assert_eq!(
            result(&c, &path, name),
            ("Invalid", "Invalid declaration", None)
        );
    }
    // Directories reached through symbolic links don't load.
    let linked = result(&c, "~/.openclaw/hooks/linked/HOOK.md", "linked");
    assert_eq!((linked.0, linked.1), ("Disabled", "Link not loaded"));
}

#[test]
fn built_in_hooks_are_listed_from_their_switches() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{hooks:{internal:{entries:{'session-memory':{},'command-logger':{enabled:false},custom:{}}}}}",
    );
    assert_eq!(
        result(&c, CONFIG, "hooks.internal.entries.session-memory"),
        HERE
    );
    assert_eq!(
        result(&c, CONFIG, "hooks.internal.entries.command-logger"),
        HERE
    );
    assert_eq!(result(&c, CONFIG, "hooks.internal.entries.custom"), HERE);
}

#[test]
fn extra_hook_folders_are_loaded_first_and_open_the_rest() {
    let f = Fixture::new();
    hook(&f, "extra/log", EVENTS);
    hook(&f, ".openclaw/hooks/log", EVENTS);
    hook(&f, ".openclaw/hooks/other", EVENTS);
    let c = with_config(&f, "{hooks:{internal:{load:{extraDirs:['~/extra']}}}}");
    // Within a source category, later entries take precedence.
    assert_eq!(
        result(&c, "~/extra/log/HOOK.md", "log"),
        (
            "Overridden",
            "Higher priority",
            Some("~/.openclaw/hooks/log/HOOK.md")
        )
    );
    assert_eq!(
        fact(&c, "~/.openclaw/hooks/other/HOOK.md", "other")
            .state
            .key(),
        "Selected"
    );
}

#[test]
fn plugins_follow_the_lists_and_switches() {
    let f = Fixture::new();
    let shared = plugin(
        &f,
        ".openclaw/extensions/one",
        "One",
        r#","description":"First""#,
    );
    let inner = plugin(
        &f,
        ".openclaw/workspace/.openclaw/extensions/two",
        "two",
        "",
    );
    let state = |plugins: &str, path: &str, name: &str| {
        let c = with_config(&f, &format!("{{plugins:{plugins}}}"));
        let found = result(&c, path, name);
        format!("{} / {}", found.0, found.1)
    };
    let on = "Selected / Declared here";
    let off = "Disabled / Switched off";
    assert_eq!(state("{}", &shared, "One"), on);
    assert_eq!(state("{enabled:false}", &shared, "One"), off);
    assert_eq!(state("{deny:['one']}", &shared, "One"), off);
    assert_eq!(state("{allow:['two']}", &shared, "One"), off);
    assert_eq!(
        state("{entries:{one:{enabled:false}}}", &shared, "One"),
        off
    );
    // Workspace plugins are disabled by default.
    assert_eq!(state("{}", &inner, "two"), off);
    assert_eq!(state("{allow:['two']}", &inner, "two"), on);
    assert_eq!(state("{entries:{two:{enabled:true}}}", &inner, "two"), on);
    // Once an allow list exists, even an explicitly enabled plugin must appear on it.
    assert_eq!(
        state("{allow:['x'],entries:{two:{enabled:true}}}", &inner, "two"),
        off
    );
    let c = with_config(&f, "{}");
    assert_eq!(
        fact(&c, &shared, "One").description.as_deref(),
        Some("First")
    );
}

#[test]
fn only_the_chosen_memory_plugin_is_enabled() {
    let f = Fixture::new();
    let path = plugin(
        &f,
        ".openclaw/extensions/notes",
        "notes",
        r#","kind":"memory""#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(result(&c, &path, "notes").0, "Disabled");
    let c = with_config(&f, "{plugins:{slots:{memory:'notes'}}}");
    assert_eq!(result(&c, &path, "notes"), HERE);
}

#[test]
fn configured_plugins_win_and_unlisted_ones_stay_in_the_configuration() {
    let f = Fixture::new();
    let listed = plugin(&f, "dev/one", "one", "");
    let shared = plugin(&f, ".openclaw/extensions/one", "one", "");
    let two = plugin(&f, ".openclaw/extensions/two", "two", "");
    let inner = plugin(
        &f,
        ".openclaw/workspace/.openclaw/extensions/two",
        "two",
        "",
    );
    let c = with_config(
        &f,
        "{plugins:{load:{paths:['~/dev/one']},entries:{two:{enabled:true},browser:{enabled:true}}}}",
    );
    assert_eq!(fact(&c, &listed, "one").state.key(), "Selected");
    assert_eq!(
        result(&c, &shared, "one"),
        ("Overridden", "Higher priority", Some(listed.as_str()))
    );
    // The copy in the configuration directory takes precedence if installed with a command.
    // Otherwise, the workspace copy takes precedence.
    for (path, other) in [(&two, &inner), (&inner, &two)] {
        assert_eq!(
            result(&c, path, "two"),
            ("Unconfirmed", "Runtime required", Some(other.as_str()))
        );
    }
    assert_eq!(result(&c, CONFIG, "plugins.entries.browser"), HERE);
}

#[test]
fn a_plugin_folder_uses_one_manifest() {
    let f = Fixture::new();
    f.home(
        ".openclaw/extensions/pack/.codex-plugin/plugin.json",
        r#"{"name":"My Pack"}"#,
    );
    f.home(
        ".openclaw/extensions/pack/.claude-plugin/plugin.json",
        r#"{"name":"pack"}"#,
    );
    f.home(
        ".openclaw/extensions/old.bak/plugin.json",
        r#"{"name":"old"}"#,
    );
    f.home(
        ".openclaw/extensions/bad/openclaw.plugin.json",
        r#"{"id":"bad"}"#,
    );
    f.home(".openclaw/extensions/bad/index.js", "");
    let c = with_config(&f, "{}");
    let first = "~/.openclaw/extensions/pack/.codex-plugin/plugin.json";
    let second = "~/.openclaw/extensions/pack/.claude-plugin/plugin.json";
    assert_eq!(
        result(&c, first, "my-pack"),
        ("Selected", "Declared here", Some(second))
    );
    assert_eq!(
        result(&c, second, "pack"),
        ("Overridden", "Ignored compatibility file", Some(first))
    );
    // The native manifest lacks a settings schema.
    let bad = "~/.openclaw/extensions/bad/openclaw.plugin.json";
    assert_eq!(
        result(&c, bad, "bad"),
        ("Invalid", "Invalid declaration", None)
    );
    assert!(!paths(&c).iter().any(|path| path.contains("old.bak")));
}

#[test]
fn only_a_configured_folder_can_be_the_item_itself() {
    let f = Fixture::new();
    hook(&f, "extra", EVENTS);
    hook(&f, ".openclaw/hooks", EVENTS);
    hook(&f, ".openclaw/hooks/log", EVENTS);
    let listed = plugin(&f, "dev", "dev", "");
    let inside = plugin(&f, "dev/inner", "inner", "");
    let stray = plugin(&f, ".openclaw/extensions", "stray", "");
    let one = plugin(&f, ".openclaw/extensions/one", "one", "");
    let c = with_config(
        &f,
        "{hooks:{internal:{load:{extraDirs:['~/extra']}}},plugins:{load:{paths:['~/dev']}}}",
    );
    let hooks: Vec<_> = paths(&c)
        .into_iter()
        .filter(|path| path.ends_with("HOOK.md"))
        .collect();
    assert_eq!(hooks, ["~/extra/HOOK.md", "~/.openclaw/hooks/log/HOOK.md"]);
    for (path, name) in [(&listed, "dev"), (&one, "one")] {
        assert_eq!(fact(&c, path, name).state.key(), "Selected", "{path}");
    }
    for (path, name) in [(&inside, "inner"), (&stray, "extensions")] {
        let found = result(&c, path, name);
        assert_eq!((found.0, found.1), ("Disabled", "Not read"), "{path}");
    }
}

#[test]
fn gateway_hooks_use_only_the_default_workspace() {
    let f = Fixture::new();
    for dir in ["one", "two", "team"] {
        hook(&f, &format!("{dir}/hooks/custom"), EVENTS);
    }
    for (roster, dir) in [
        ("entries:{a:{workspace:'~/one'}}", "one"),
        (
            "ownership:'explicit',defaults:{workspace:'~/team'},entries:{a:{workspace:'~/one'},b:{workspace:'~/two'}}",
            "team",
        ),
    ] {
        let c = with_config(
            &f,
            &format!(
                "{{agents:{{{roster}}},hooks:{{internal:{{entries:{{custom:{{enabled:true}}}}}}}}}}"
            ),
        );
        assert_eq!(
            result(&c, &format!("~/{dir}/hooks/custom/HOOK.md"), "custom"),
            HERE
        );
        assert!(
            !c.files
                .iter()
                .any(|file| file.path == "~/two/hooks/custom/HOOK.md")
        );
    }
}

#[test]
fn workspace_dir_is_a_hook_default_only() {
    let f = Fixture::new();
    hook(
        &f,
        ".openclaw/hooks/custom",
        r#"{"openclaw":{"events":["command"],"requires":{"config":["workspace.dir"]}}}"#,
    );
    f.home(".openclaw/skills/lint/SKILL.md","---\nname: lint\ndescription: demo\nmetadata: {\"openclaw\":{\"requires\":{\"config\":[\"workspace.dir\"]}}}\n---\nbody");
    let c = with_config(&f, "{hooks:{internal:{entries:{custom:{enabled:true}}}}}");
    assert_eq!(
        state(&c, "~/.openclaw/skills/lint/SKILL.md", "lint"),
        "Disabled / Switched off"
    );
    assert_eq!(
        result(&c, "~/.openclaw/hooks/custom/HOOK.md", "custom"),
        HERE
    );
}

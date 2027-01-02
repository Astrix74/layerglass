//! Tests content administrators supply in the system directory. The current user owns the test
//! system root, so ownership checks use that user.
// Changes fixture permissions only under the temporary system root.
#![allow(clippy::disallowed_methods)]
use super::*;
use std::os::unix::fs::PermissionsExt;

/// The system directory relative to the system root.
const ROOT: &str = "Library/Application Support/Kimi/Code";

/// Writes a managed file that only its owner can modify.
fn managed(f: &Fixture, name: &str, text: &str) {
    f.system(&format!("{ROOT}/{name}"), text);
    let mut path = f.roots.system.join(ROOT).join(name);
    mode(&path, 0o644);
    while path.pop() && path.starts_with(f.roots.system.join(ROOT)) {
        mode(&path, 0o755);
    }
}

/// Sets file permissions.
fn mode(path: &std::path::Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// The path to a managed file as shown in the report.
fn shown(f: &Fixture, c: &Reported, name: &str) -> String {
    let path = f.roots.system.join(ROOT).join(name);
    let path = path.to_string_lossy();
    c.files
        .iter()
        .map(|file| &file.path)
        .find(|shown| path.ends_with(shown.as_str()) || shown.ends_with(&*path))
        .unwrap_or_else(|| panic!("no entry for {path}"))
        .clone()
}

#[test]
fn managed_settings_win_and_tables_merge() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "default_model = \"mine\"\n[thinking]\neffort = \"low\"\n",
    );
    managed(&f, "config.toml", "default_model = \"company\"\n");
    managed(&f, "config.d/10-extra.toml", "default_model = \"later\"\n");
    let c = personal(&f);
    let first = shown(&f, &c, "config.toml");
    let last = shown(&f, &c, "config.d/10-extra.toml");
    assert_eq!(result(&c, &last, "default_model").0, "Selected");
    assert_eq!(result(&c, &first, "default_model").0, "Overridden");
    assert_eq!(result(&c, CONFIG, "default_model").0, "Overridden");
    assert_eq!(result(&c, CONFIG, "thinking.effort"), HERE);
}

#[test]
fn a_file_others_can_change_is_skipped() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model = \"mine\"\n");
    managed(&f, "config.toml", "default_model = \"company\"\n");
    mode(&f.roots.system.join(ROOT).join("config.toml"), 0o666);
    let c = personal(&f);
    let path = shown(&f, &c, "config.toml");
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    assert_eq!(c.first(file).state, State::Disabled);
    assert_eq!(c.first(file).reason, Reason::UnsafePermissions);
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
}

#[test]
fn a_policy_turns_off_what_it_forbids() {
    let f = Fixture::new();
    managed(
        &f,
        "policy.toml",
        "[models]\nallowed_models = [\"kimi-*\"]\n\
         [mcp]\ndenied_servers = [\"docs\"]\n\
         [hooks]\ndisabled = [\"Stop\"]\n\
         [permission]\nallow_managed_rules_only = true\nallowed_modes = [\"manual\"]\n\
         [plugins]\nallowed_plugins = [\"kit\"]\n",
    );
    f.home(
        ".kimi-code/config.toml",
        "default_permission_mode = \"yolo\"\n\
         [models.main]\nmodel = \"kimi-k3\"\n[models.other]\nmodel = \"gpt\"\n\
         [permission]\nallow = [{ pattern = \"Read\" }]\n\
         [[hooks]]\nevent = \"Stop\"\ncommand = \"a\"\n\
         [[hooks]]\nevent = \"PreToolUse\"\ncommand = \"a\"\n",
    );
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"a"},"api":{"command":"a"}}}"#,
    );
    for id in ["kit", "old"] {
        plugin(&f, id, &format!(r#"{{"name":"{id}"}}"#));
    }
    installed(&f, &[("kit", true), ("old", true)]);
    let c = personal(&f);
    let policy = shown(&f, &c, "policy.toml");
    let off = ("Disabled", "Switched off", Some(policy.as_str()));
    let servers = "~/.kimi-code/mcp.json";
    assert_eq!(result(&c, CONFIG, "models.other"), off);
    assert_eq!(result(&c, CONFIG, "models.main"), HERE);
    assert_eq!(result(&c, CONFIG, "default_permission_mode"), off);
    assert_eq!(result(&c, CONFIG, "permission.allow"), off);
    assert_eq!(result(&c, CONFIG, "Stop"), off);
    assert_eq!(result(&c, CONFIG, "PreToolUse"), HERE);
    assert_eq!(result(&c, servers, "docs"), off);
    assert_eq!(result(&c, servers, "api"), HERE);
    assert_eq!(result(&c, &manifest("old"), "old"), off);
    assert_eq!(result(&c, &manifest("kit"), "kit"), HERE);
    assert_eq!(result(&c, &policy, "mcp.denied_servers"), HERE);
}

#[test]
fn an_invalid_policy_prevents_startup() {
    let f = Fixture::new();
    managed(
        &f,
        "policy.toml",
        "[mcp]\ndenied_servers = \"docs\"\nallow_managed_only = false\n",
    );
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"a"}}}"#,
    );
    let c = personal(&f);
    let policy = shown(&f, &c, "policy.toml");
    assert_eq!(result(&c, &policy, "mcp.denied_servers"), WRONG);
    assert_eq!(result(&c, &policy, "mcp.allow_managed_only").0, "Disabled");
    assert_eq!(
        result(&c, "~/.kimi-code/mcp.json", "docs"),
        ("Disabled", "Invalid sibling", Some(policy.as_str()))
    );
}

#[test]
fn managed_servers_stand_apart_from_a_broken_personal_file() {
    let f = Fixture::new();
    managed(
        &f,
        "mcp.json",
        r#"{"mcpServers":{"company":{"command":"a"}}}"#,
    );
    managed(&f, "AGENTS.md", "company rules");
    f.home(".kimi-code/mcp.json", "{");
    let c = personal(&f);
    let servers = shown(&f, &c, "mcp.json");
    assert_eq!(result(&c, &servers, "company"), HERE);
    let rules = shown(&f, &c, "AGENTS.md");
    assert_eq!(result(&c, &rules, "AGENTS.md"), HERE);
}

#[test]
fn a_managed_plugin_comes_before_an_installed_one() {
    let f = Fixture::new();
    plugin(&f, "kit", r#"{"name":"kit"}"#);
    installed(&f, &[("kit", true)]);
    managed(&f, "plugins/tools/kimi.plugin.json", r#"{"name":"Kit"}"#);
    managed(
        &f,
        "plugins/tools/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Example.\n---\nBody\n",
    );
    f.home(
        ".kimi-code/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Example.\n---\nBody\n",
    );
    let c = personal(&f);
    let company = shown(&f, &c, "plugins/tools/kimi.plugin.json");
    let agent = shown(&f, &c, "plugins/tools/agents/reviewer.md");
    let personal = manifest("kit");
    let replaces = ("Selected", "Declared here", Some(personal.as_str()));
    assert_eq!(result(&c, &company, "kit"), replaces);
    let replaced = ("Overridden", "Higher priority", Some(company.as_str()));
    assert_eq!(result(&c, &personal, "kit"), replaced);
    assert_eq!(result(&c, &agent, "reviewer").0, "Selected");
    let own = "~/.kimi-code/agents/reviewer.md";
    let replaced = ("Overridden", "Higher priority", Some(agent.as_str()));
    assert_eq!(result(&c, own, "reviewer"), replaced);
}

#[test]
fn one_file_others_can_change_skips_the_whole_managed_plugin() {
    let f = Fixture::new();
    managed(&f, "plugins/kit/kimi.plugin.json", r#"{"name":"kit"}"#);
    managed(&f, "plugins/kit/notes/read.txt", "x");
    let notes = f.roots.system.join(ROOT).join("plugins/kit/notes/read.txt");
    mode(&notes, 0o666);
    let c = personal(&f);
    let path = shown(&f, &c, "plugins/kit/kimi.plugin.json");
    let file = c.files.iter().find(|file| file.path == path).unwrap();
    assert_eq!(c.first(file).state, State::Disabled);
    assert_eq!(c.first(file).reason, Reason::UnsafePermissions);
}

#[test]
fn tables_and_rule_lists_merge_but_arrays_and_subagent_choices_are_replaced() {
    let f = Fixture::new();
    let both = r#"
tools.disabled = ["Read"]
providers.api.type = "openai"
secondary_model.models.demo = {description = "test"}
permission.rules = [{decision="deny",pattern="Read"}]
hooks = [{event="Stop",command="demo"}]
"#;
    f.home(".kimi-code/config.toml", both);
    managed(&f, "config.toml", both);
    let c = personal(&f);
    let path = shown(&f, &c, "config.toml");
    for key in ["providers.api", "permission.rules", "Stop"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Selected", "Merged", Some(path.as_str()))
        );
        assert_eq!(result(&c, &path, key), ("Selected", "Merged", Some(CONFIG)));
    }
    for key in ["tools.disabled", "secondary_model.models.demo"] {
        assert_eq!(
            result(&c, CONFIG, key),
            ("Overridden", "Higher priority", Some(path.as_str()))
        );
        assert_eq!(
            result(&c, &path, key),
            ("Selected", "Higher priority", Some(CONFIG))
        );
    }
}

#[test]
fn managed_fragments_replace_short_rules_and_append_full_rules() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "permission.allow=[{pattern='Read'}]\npermission.deny=[{pattern='Bash'}]\n",
    );
    managed(
        &f,
        "policy.toml",
        "permission.allow_managed_rules_only=true\n",
    );
    let rules =
        "permission.ask=[{pattern='Edit'}]\npermission.rules=[{decision='deny',pattern='Read'}]\n";
    managed(&f, "config.toml", rules);
    managed(&f, "config.d/site.toml", rules);
    let c = personal(&f);
    let path = shown(&f, &c, "config.toml");
    let other = shown(&f, &c, "config.d/site.toml");
    assert_eq!(result(&c, CONFIG, "permission.allow").0, "Disabled");
    assert_eq!(result(&c, CONFIG, "permission.deny"), HERE);
    assert_eq!(
        result(&c, &path, "permission.ask"),
        ("Overridden", "Higher priority", Some(other.as_str()))
    );
    assert_eq!(
        result(&c, &path, "permission.rules"),
        ("Selected", "Merged", Some(other.as_str()))
    );
}

#[test]
fn a_missing_managed_fragment_can_change_user_settings() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model='personal'\n");
    managed(&f, "config.toml", &" ".repeat(10 * 1024 * 1024));
    let c = personal(&f);
    let path = shown(&f, &c, "config.toml");
    assert_eq!(
        result(&c, CONFIG, "default_model"),
        ("Unconfirmed", "Incomplete source", Some(path.as_str()))
    );
}

#[test]
fn managed_invalid_files_block_active_rows_but_not_unknown_or_untrusted_data() {
    for (name, text) in [
        ("config.toml", "[broken"),
        ("config.d/site.toml", "thinking.enabled='no'"),
        ("config.toml", "hooks=[{event='Bad',command='demo'}]"),
        ("policy.toml", "permission.allowed_modes=[]"),
        ("mcp.json", r#"{"mcpServers":{"broken":{"command":3}}}"#),
        ("mcp.json", "{"),
        ("plugins/kit/kimi.plugin.json", r#"{"version":"1"}"#),
        (
            "plugins/kit/kimi.plugin.json",
            r#"{"name":"kit","skills":"./missing"}"#,
        ),
        (
            "plugins/kit/kimi.plugin.json",
            r#"{"name":"kit","hooks":[{"event":"Stop"}]}"#,
        ),
        (
            "plugins/kit/kimi.plugin.json",
            r#"{"name":"kit","version":3}"#,
        ),
    ] {
        let f = Fixture::new();
        f.home(".kimi-code/config.toml", "default_model='personal'\n");
        f.home(".kimi-code/skills/demo.md", "demo");
        managed(&f, name, text);
        let c = personal(&f);
        let bad = shown(&f, &c, name);
        if name.ends_with("kimi.plugin.json") {
            let entry = fact(&c, &bad, "kit");
            assert_eq!(
                entry.owner,
                Some(layerglass_core::model::FieldOwner::Plugin)
            );
            assert!(!entry.fields.is_empty(), "{text}");
        }
        let disabled = ("Disabled", "Invalid sibling", Some(bad.as_str()));
        assert_eq!(
            result(&c, CONFIG, "default_model"),
            disabled,
            "{name} {text}"
        );
        assert_eq!(
            result(&c, "~/.kimi-code/skills/demo.md", "demo"),
            disabled,
            "{name} {text}"
        );
    }
}

#[test]
fn managed_files_validate_after_merging_and_ignore_unknown_policy_keys() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model='demo'\n");
    managed(&f, "config.toml", "thinking.enabled='no'\n");
    managed(&f, "config.d/fix.toml", "thinking.enabled=false\n");
    managed(
        &f,
        "policy.toml",
        "future=4\nmcp.future=2\nmcp.allowed_servers=['one']\n",
    );
    let c = personal(&f);
    let first = shown(&f, &c, "config.toml");
    let last = shown(&f, &c, "config.d/fix.toml");
    let policy = shown(&f, &c, "policy.toml");
    assert_eq!(
        result(&c, &first, "thinking.enabled"),
        ("Overridden", "Higher priority", Some(last.as_str()))
    );
    assert_eq!(
        result(&c, &policy, "future"),
        ("Declared", "Loading not checked", None)
    );
    assert_eq!(
        result(&c, &policy, "mcp.future"),
        ("Declared", "Loading not checked", None)
    );
    assert_eq!(result(&c, &policy, "mcp.allowed_servers"), HERE);
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
}

#[test]
fn trusted_managed_plugins_are_checked_before_policy_filters() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model='demo'");
    managed(&f, "plugins/one/kimi.plugin.json", r#"{"name":"demo"}"#);
    managed(&f, "plugins/two/kimi.plugin.json", r#"{"name":"Demo"}"#);
    managed(&f, "policy.toml", r#"plugins.denied_plugins=['demo']"#);
    let c = personal(&f);
    let second = shown(&f, &c, "plugins/two/kimi.plugin.json");
    assert_eq!(
        result(&c, CONFIG, "default_model"),
        ("Disabled", "Invalid sibling", Some(second.as_str()))
    );
    managed(&f, "plugins/two/kimi.plugin.json", r#"{"name":"two"}"#);
    managed(&f, "plugins/no-manifest/readme.txt", "text");
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "default_model").1, "Invalid sibling");
    mode(
        &f.roots.system.join(ROOT).join("plugins/no-manifest"),
        0o777,
    );
    assert_eq!(result(&personal(&f), CONFIG, "default_model"), HERE);
}

#[test]
fn managed_instructions_include_headings_and_joined_plugin_prompts() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model='demo'");
    let header = "# Organization-Managed Policy Instructions\n\n## AGENTS.md\n\n";
    managed(&f, "AGENTS.md", &"a".repeat(65536 - header.len()));
    assert_eq!(result(&personal(&f), CONFIG, "default_model"), HERE);
    managed(
        &f,
        "plugins/kit/kimi.plugin.json",
        r#"{"name":"kit","systemPrompt":"x"}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "default_model").1, "Invalid sibling");
    managed(&f, "AGENTS.md", "short");
    managed(
        &f,
        "plugins/kit/kimi.plugin.json",
        r#"{"name":"kit","systemPromptPath":"./note.md"}"#,
    );
    managed(&f, "plugins/kit/note.md", &"a".repeat(32769));
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "default_model").1, "Invalid sibling");
    managed(&f, "plugins/kit/note.md", "ok");
    assert_eq!(result(&personal(&f), CONFIG, "default_model"), HERE);
}

#[test]
fn valid_managed_adjustments_can_lack_a_connection_without_preventing_startup() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "default_model='demo'");
    managed(
        &f,
        "mcp.json",
        r#"{"mcpServers":{"missing":{"enabled":false}}}"#,
    );
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
    managed(&f, "mcp.json", "   ");
    let c = personal(&f);
    assert_eq!(result(&c, CONFIG, "default_model"), HERE);
}

#[test]
fn a_policy_marks_all_bad_settings_and_points_to_the_failure() {
    let f = Fixture::new();
    managed(
        &f,
        "policy.toml",
        "permission.allowed_modes=[]\nmcp.allow_managed_only=7\ntools.disabled=['Demo']",
    );
    let c = personal(&f);
    let path = shown(&f, &c, "policy.toml");
    assert_eq!(result(&c, &path, "permission.allowed_modes"), WRONG);
    assert_eq!(result(&c, &path, "mcp.allow_managed_only"), WRONG);
    assert_eq!(
        result(&c, &path, "tools.disabled"),
        ("Disabled", "Invalid sibling", Some(path.as_str()))
    );
}

#[test]
fn unreadable_policy_can_affect_only_restricted_options() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "default_permission_mode='manual'\nthinking.effort='high'\n",
    );
    managed(&f, "policy.toml", &" ".repeat(10 * 1024 * 1024));
    let c = personal(&f);
    let policy = shown(&f, &c, "policy.toml");
    assert_eq!(
        result(&c, CONFIG, "default_permission_mode"),
        ("Unconfirmed", "Incomplete source", Some(policy.as_str()))
    );
    assert_eq!(result(&c, CONFIG, "thinking.effort"), HERE);
}

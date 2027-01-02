//! Plugin formats and contents.
use super::*;

/// The directory for plugins under the configuration directory.
const EXTENSIONS: &str = ".openclaw/extensions";

/// Schemas declared by Agent Plugins manifests and server files.
const PLUGIN_SCHEMA: &str = "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json";
const MCP_SCHEMA: &str = "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json";

/// Plugin bundle commands load only when plugin settings are present.
const OPEN: &str = "{plugins:{enabled:true}}";

/// Writes a plugin file and returns its path in the report.
fn put(f: &Fixture, path: &str, text: &str) -> String {
    f.home(&format!("{EXTENSIONS}/{path}"), text);
    format!("~/{EXTENSIONS}/{path}")
}

/// Creates a native plugin with an entry file and returns its manifest path. `more` supplies
/// additional manifest fields.
fn native(f: &Fixture, id: &str, more: &str) -> String {
    put(f, &format!("{id}/index.js"), "");
    let text = format!(r#"{{"id":"{id}","configSchema":{{}}{more}}}"#);
    put(f, &format!("{id}/openclaw.plugin.json"), &text)
}

/// Creates a Claude Code plugin bundle and returns its manifest path.
fn claude(f: &Fixture, name: &str, more: &str) -> String {
    let text = format!(r#"{{"name":"{name}"{more}}}"#);
    put(f, &format!("{name}/.claude-plugin/plugin.json"), &text)
}

/// Configuration that disables a plugin.
fn without(name: &str) -> String {
    format!("{{plugins:{{entries:{{{name}:{{enabled:false}}}}}}}}")
}

/// The result for a usable item.
const ON: &str = "Selected / Declared here";
/// The result for an item disabled by a switch.
const OFF: &str = "Disabled / Switched off";

#[test]
fn the_package_entry_decides_before_any_manifest() {
    let f = Fixture::new();
    let pack = claude(&f, "both", "");
    let own = native(&f, "both", "");
    // Without an explicit entry point, the bundle manifest takes precedence over the native
    // manifest.
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &pack, "both"), ON);
    assert_eq!(
        result(&c, &own, "both"),
        ("Overridden", "Ignored compatibility file", Some(&*pack))
    );
    put(
        &f,
        "both/package.json",
        r#"{"openclaw":{"extensions":["./index.js"]}}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &own, "both"), ON);
    assert_eq!(
        result(&c, &pack, "both"),
        ("Overridden", "Ignored compatibility file", Some(&*own))
    );
    // An invalid entry point prevents the entire directory from loading.
    put(&f, "both/package.json", r#"{"openclaw":{"extensions":[]}}"#);
    let c = with_config(&f, "{}");
    for path in [&own, &pack] {
        assert_eq!(state(&c, path, "both"), "Invalid / Invalid declaration");
    }
}

#[test]
fn a_native_plugin_needs_an_entry() {
    let f = Fixture::new();
    let path = put(
        &f,
        "notes/openclaw.plugin.json",
        r#"{"id":"notes","configSchema":{},"skills":["./skills"]}"#,
    );
    put(&f, "notes/skills/lint/SKILL.md", &named("lint"));
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "notes"), "Invalid / Missing entry");
    // Don't expand the contents of plugins that haven't loaded.
    assert!(c.listed("Skills").is_empty());
}

#[test]
fn an_agent_plugin_must_name_the_standard() {
    let f = Fixture::new();
    let good = put(
        &f,
        "good/plugin.json",
        &format!(r#"{{"$schema":"{PLUGIN_SCHEMA}","name":"good"}}"#),
    );
    let bad = put(&f, "bad/plugin.json", r#"{"name":"bad"}"#);
    let lint = put(&f, "good/skills/lint/SKILL.md", &named("lint"));
    let deep = put(&f, "good/skills/group/deep/SKILL.md", &named("deep"));
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &good, "good"), ON);
    assert_eq!(state(&c, &bad, "bad"), "Disabled / Not read");
    assert_eq!(state(&c, &lint, "lint"), ON);
    // Check only skill directories directly under this directory.
    assert!(!paths(&c).contains(&deep.as_str()));
}

#[test]
fn a_claude_pack_may_have_no_manifest() {
    let f = Fixture::new();
    let lint = put(&f, "loose/skills/lint/SKILL.md", &named("lint"));
    put(&f, "empty/readme.md", "nothing");
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &lint, "lint"), ON);
    assert_eq!(state(&c, &lint, "loose"), ON);
    // Use the directory name as the ID. The switch still works.
    let c = with_config(&f, &without("loose"));
    assert_eq!(state(&c, &lint, "lint"), OFF);
    assert_eq!(state(&c, &lint, "loose"), OFF);
    assert!(!paths(&c).iter().any(|path| path.contains("empty")));
}

#[test]
fn a_native_plugin_only_offers_the_listed_folders() {
    let f = Fixture::new();
    let more = r#","skills":["./skills"],"mcpServers":{"docs":{"command":"docs"},"live":{"command":"live","enabledByConfig":["live","on"]}}"#;
    let manifest = native(&f, "notes", more);
    let lint = put(&f, "notes/skills/lint/SKILL.md", &named("lint"));
    let run = put(&f, "notes/commands/run.md", "run");
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &lint, "lint"), ON);
    assert!(!paths(&c).contains(&run.as_str()));
    assert_eq!(state(&c, &manifest, "docs"), ON);
    // A server controlled by plugin settings stays disabled unless explicitly enabled.
    assert_eq!(
        result(&c, &manifest, "live"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    let c = with_config(&f, "{plugins:{entries:{notes:{config:{live:{on:true}}}}}}");
    assert_eq!(state(&c, &manifest, "live"), ON);
}

#[test]
fn everything_in_a_closed_plugin_is_closed() {
    let f = Fixture::new();
    let manifest = claude(&f, "pack", r#","hooks":["./hooks"]"#);
    let lint = put(&f, "pack/skills/lint/SKILL.md", &named("lint"));
    let run = put(&f, "pack/commands/run.md", "run");
    let log = put(
        &f,
        "pack/hooks/log/HOOK.md",
        "---\nname: log\ndescription: x\nmetadata: {\"openclaw\":{\"events\":[\"command\"]}}\n---\n",
    );
    put(&f, "pack/hooks/log/handler.ts", "");
    let mcp = put(
        &f,
        "pack/.mcp.json",
        r#"{"mcpServers":{"docs":{"command":"docs"}}}"#,
    );
    let lsp = put(&f, "pack/.lsp.json", r#"{"rust":{"command":"analyzer"}}"#);
    // The independent workspace skill `other` must stay enabled when `pack` is disabled.
    let own = ".openclaw/workspace/skills/other/SKILL.md";
    f.home(own, &named("other"));
    let items = [
        (&lint, "lint"),
        (&run, "run"),
        (&log, "log"),
        (&mcp, "docs"),
        (&lsp, "rust"),
    ];
    let open = "plugins:{enabled:true},hooks:{internal:{enabled:true}}";
    let c = with_config(&f, &format!("{{{open}}}"));
    for (path, name) in items {
        assert_eq!(state(&c, path, name), ON, "{path}");
    }
    let c = with_config(
        &f,
        "{plugins:{deny:['pack']},hooks:{internal:{enabled:true}}}",
    );
    assert_eq!(state(&c, &manifest, "pack"), OFF);
    for (path, name) in items {
        assert_eq!(
            result(&c, path, name),
            ("Disabled", "Switched off", Some(CONFIG)),
            "{path}"
        );
    }
    assert_eq!(state(&c, &format!("~/{own}"), "other"), ON);
}

#[test]
fn commands_need_plugin_settings_and_follow_the_skill_list() {
    let f = Fixture::new();
    claude(&f, "pack", "");
    let run = put(
        &f,
        "pack/commands/Team/Run All.md",
        "---\ndescription: Run everything\n---\nbody",
    );
    let hidden = put(
        &f,
        "pack/commands/hidden.md",
        "---\nname: hidden\nuser-invocable: false\n---\n",
    );
    let skill = put(&f, "pack/commands/lint/SKILL.md", &named("lint"));
    let c = with_config(&f, OPEN);
    assert_eq!(state(&c, &run, "team_run_all"), ON);
    assert_eq!(
        fact(&c, &run, "team_run_all")
            .invocation
            .as_ref()
            .unwrap()
            .command
            .as_deref(),
        Some("/team_run_all")
    );
    assert!(fact(&c, &hidden, "hidden").invocation.is_none());
    assert_eq!(
        fact(&c, &run, "team_run_all").description.as_deref(),
        Some("Run everything")
    );
    assert_eq!(state(&c, &hidden, "hidden"), "Disabled / Declared here");
    // Load skill directories under the commands directory as skills only.
    assert_eq!(fact(&c, &skill, "lint").category.key(), "Skills");
    assert_eq!(c.listed("Commands").len(), 2);
    // Without plugin settings, commands don't load. Skills still load as usual.
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &run, "team_run_all"), OFF);
    assert_eq!(state(&c, &skill, "lint"), ON);
    // If the agent has a skill allow list, commands must be on it too.
    let c = with_config(
        &f,
        "{plugins:{enabled:true},agents:{defaults:{skills:['lint']}}}",
    );
    assert_eq!(state(&c, &run, "team_run_all"), OFF);
    assert_eq!(state(&c, &skill, "lint"), ON);
}

#[test]
fn a_manifest_adds_or_replaces_default_folders() {
    let f = Fixture::new();
    put(
        &f,
        "codex/.codex-plugin/plugin.json",
        r#"{"name":"codex","skills":"./picked"}"#,
    );
    let default = put(&f, "codex/skills/a/SKILL.md", &named("a"));
    let picked = put(&f, "codex/picked/b/SKILL.md", &named("b"));
    claude(&f, "pack", r#","skills":["./more"]"#);
    let kept = put(&f, "pack/skills/c/SKILL.md", &named("c"));
    let more = put(&f, "pack/more/d/SKILL.md", &named("d"));
    put(
        &f,
        "cursor/.cursor-plugin/plugin.json",
        r#"{"name":"cursor"}"#,
    );
    let command = put(&f, "cursor/.cursor/commands/go.md", "go");
    let c = with_config(&f, OPEN);
    // Codex manifest directories replace the defaults. Claude Code manifest directories supplement
    // them.
    assert!(!paths(&c).contains(&default.as_str()));
    for (path, name) in [(&picked, "b"), (&kept, "c"), (&more, "d"), (&command, "go")] {
        assert_eq!(state(&c, path, name), ON, "{path}");
    }
}

#[test]
fn paths_outside_the_plugin_are_refused() {
    let f = Fixture::new();
    let manifest = claude(&f, "pack", r#","skills":["../../private"]"#);
    f.home(".openclaw/private/secret/SKILL.md", &named("secret"));
    // Also skip directories reached through links that lead outside the plugin directory.
    f.link(
        &f.path(".openclaw/private"),
        &format!("{EXTENSIONS}/pack/skills"),
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &manifest, "pack"), ON);
    assert_eq!(
        state(&c, &manifest, "skills"),
        "Invalid / Invalid declaration"
    );
    assert!(!paths(&c).iter().any(|path| path.contains("secret")));
}

#[test]
fn detected_but_unused_content_is_named() {
    let f = Fixture::new();
    claude(&f, "pack", "");
    let hooks = put(&f, "pack/hooks/hooks.json", r#"{"hooks":{}}"#);
    let agent = put(&f, "pack/agents/helper.md", "help");
    let c = with_config(&f, "{}");
    let found: Vec<_> = [&hooks, &agent]
        .into_iter()
        .map(|path| {
            let file = c.files.iter().find(|file| file.path == *path).unwrap();
            let fact = c.first(file);
            (fact.state.key(), fact.reason.key())
        })
        .collect();
    assert_eq!(found, [("Disabled", "Not read"); 2]);
}

#[test]
fn plugin_skills_rank_between_extra_and_personal_ones() {
    let f = Fixture::new();
    claude(&f, "a", "");
    claude(&f, "b", "");
    let first = put(&f, "a/skills/lint/SKILL.md", &named("lint"));
    let second = put(&f, "b/skills/lint/SKILL.md", &named("lint"));
    f.home("extra/lint/SKILL.md", &named("lint"));
    let extra = "~/extra/lint/SKILL.md";
    let config = "{skills:{load:{extraDirs:['~/extra']}}}";
    let c = with_config(&f, config);
    // The first plugin found takes precedence.
    assert_eq!(state(&c, &first, "lint"), ON);
    for path in [second.as_str(), extra] {
        assert_eq!(
            result(&c, path, "lint"),
            ("Overridden", "Higher priority", Some(&*first)),
            "{path}"
        );
    }
    f.home(".openclaw/skills/lint/SKILL.md", &named("lint"));
    let c = with_config(&f, config);
    assert_eq!(
        result(&c, &first, "lint"),
        (
            "Overridden",
            "Higher priority",
            Some("~/.openclaw/skills/lint/SKILL.md")
        )
    );
    // Individual skill switches also apply to skills in plugins.
    let c = with_config(&f, "{skills:{entries:{lint:{enabled:false}}}}");
    assert_eq!(
        c.listed("Skills")
            .iter()
            .filter(|(path, _)| *path == CONFIG)
            .count(),
        0
    );
}

#[test]
fn plugin_hooks_rank_below_the_shared_ones() {
    let f = Fixture::new();
    let text = "---\nname: log\ndescription: x\nmetadata: {\"openclaw\":{\"events\":[\"command\"]}}\n---\n";
    for name in ["a", "b"] {
        put(
            &f,
            &format!("{name}/.codex-plugin/plugin.json"),
            &format!(r#"{{"name":"{name}"}}"#),
        );
        put(&f, &format!("{name}/hooks/log/HOOK.md"), text);
        put(&f, &format!("{name}/hooks/log/handler.js"), "");
    }
    let path = |name: &str| format!("~/{EXTENSIONS}/{name}/hooks/log/HOOK.md");
    let c = with_config(&f, "{hooks:{internal:{enabled:true}}}");
    assert_eq!(state(&c, &path("a"), "log"), ON);
    assert_eq!(
        result(&c, &path("b"), "log"),
        ("Overridden", "Higher priority", Some(&*path("a")))
    );
    // If hooks aren't all enabled, check the runtime records.
    let c = with_config(&f, "{}");
    assert_eq!(
        state(&c, &path("a"), "log"),
        "Unconfirmed / Runtime required"
    );
    f.home(".openclaw/hooks/log/HOOK.md", text);
    f.home(".openclaw/hooks/log/handler.js", "");
    let c = with_config(&f, "{hooks:{internal:{enabled:true}}}");
    assert_eq!(
        result(&c, &path("a"), "log"),
        (
            "Overridden",
            "Higher priority",
            Some("~/.openclaw/hooks/log/HOOK.md")
        )
    );
}

#[test]
fn servers_of_the_same_name_are_merged_and_the_configuration_wins() {
    let f = Fixture::new();
    claude(&f, "a", "");
    claude(&f, "b", "");
    let first = put(
        &f,
        "a/.mcp.json",
        r#"{"mcpServers":{"docs":{"command":"docs"},"gone":{"command":"x"},"bad":7}}"#,
    );
    let second = put(
        &f,
        "b/.mcp.json",
        r#"{"docs":{"env":{"TOKEN":"fixture-private-key"}},"gone":{"command":null},"site":{"type":"http","url":"https://example.org"},"off":{"command":"x","enabled":false}}"#,
    );
    let c = with_config(&f, "{}");
    // The second declaration lacks a command and can connect only after merging with the first.
    assert_eq!(
        result(&c, &first, "docs"),
        ("Selected", "Merged", Some(&*second))
    );
    assert_eq!(
        result(&c, &second, "docs"),
        ("Selected", "Merged", Some(&*first))
    );
    // A null value removes the command.
    assert_eq!(state(&c, &first, "gone"), "Invalid / Missing connection");
    assert_eq!(state(&c, &first, "bad"), "Invalid / Invalid declaration");
    assert_eq!(state(&c, &second, "site"), ON);
    assert_eq!(state(&c, &second, "off"), "Disabled / Declared here");
    assert!(!format!("{:?}", c.scan.report()).contains("fixture-private-key"));
    let c = with_config(&f, "{mcp:{servers:{docs:{command:'own'}}}}");
    for path in [&first, &second] {
        assert_eq!(
            result(&c, path, "docs"),
            ("Overridden", "Higher priority", Some(CONFIG))
        );
    }
}

#[test]
fn a_manifest_can_name_more_server_files_or_write_them_inline() {
    let f = Fixture::new();
    claude(
        &f,
        "listed",
        r#","mcpServers":"./tools.json","lspServers":["./lsp.json"]"#,
    );
    let tools = put(
        &f,
        "listed/tools.json",
        r#"{"servers":{"a":{"command":"a"}}}"#,
    );
    let lsp = put(
        &f,
        "listed/lsp.json",
        r#"{"lspServers":{"rust":{"command":"analyzer"},"remote":{"url":"https://example.org"}}}"#,
    );
    let inline = claude(
        &f,
        "inline",
        r#","mcpServers":{"b":{"command":"b"}},"lspServers":{"go":{"command":"gopls"}}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &tools, "a"), ON);
    assert_eq!(state(&c, &lsp, "rust"), ON);
    // Language servers can start only through a command.
    assert_eq!(state(&c, &lsp, "remote"), "Invalid / Missing connection");
    assert_eq!(state(&c, &inline, "b"), ON);
    // OpenClaw ignores language servers declared directly in the manifest.
    assert!(
        !c.listed("Code intelligence")
            .contains(&(inline.as_str(), "go"))
    );
}

#[test]
fn an_agent_server_must_follow_the_standard() {
    let f = Fixture::new();
    put(
        &f,
        "std/plugin.json",
        &format!(r#"{{"$schema":"{PLUGIN_SCHEMA}","name":"std"}}"#),
    );
    let servers = r#"{
        "local":{"type":"stdio","command":"./bin/run","cwd":"${PLUGIN_ROOT}/work"},
        "site":{"type":"streamable-http","url":"https://example.org"},
        "path":{"type":"stdio","command":"/usr/bin/run"},
        "out":{"type":"stdio","command":"./../run"},
        "env":{"type":"stdio","command":"run","env":{"PLUGIN_ROOT":"x"}},
        "cwd":{"type":"stdio","command":"run","cwd":"work"},
        "extra":{"type":"stdio","command":"run","enabled":true},
        "bare":{"command":"run"}
    }"#;
    let text = |schema: &str| format!(r#"{{"$schema":"{schema}","mcpServers":{servers}}}"#);
    let mcp = put(&f, "std/mcp.json", &text(MCP_SCHEMA));
    let c = with_config(&f, "{}");
    for name in ["local", "site"] {
        assert_eq!(state(&c, &mcp, name), ON, "{name}");
    }
    for name in ["path", "out", "env", "cwd", "extra", "bare"] {
        assert_eq!(
            state(&c, &mcp, name),
            "Invalid / Invalid declaration",
            "{name}"
        );
    }
    // Ignore the entire file if it doesn't specify the schema.
    put(&f, "std/mcp.json", &text("other"));
    let c = with_config(&f, "{}");
    let names: Vec<_> = c.listed("MCP").into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["mcpServers"]);
}

#[test]
fn a_linked_plugin_is_read_and_a_workspace_plugin_waits_for_its_switch() {
    let f = Fixture::new();
    f.home(
        "dev/pack/.claude-plugin/plugin.json",
        r#"{"name":"linked"}"#,
    );
    f.home("dev/pack/skills/lint/SKILL.md", &named("lint"));
    f.link(&f.path("dev/pack"), &format!("{EXTENSIONS}/pack"));
    let inner = ".openclaw/workspace/.openclaw/extensions/team";
    f.home(
        &format!("{inner}/.claude-plugin/plugin.json"),
        r#"{"name":"team"}"#,
    );
    f.home(&format!("{inner}/skills/ship/SKILL.md"), &named("ship"));
    let lint = format!("~/{EXTENSIONS}/pack/skills/lint/SKILL.md");
    let ship = format!("~/{inner}/skills/ship/SKILL.md");
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &lint, "lint"), ON);
    assert_eq!(state(&c, &ship, "ship"), OFF);
    let c = with_config(&f, "{plugins:{entries:{team:{enabled:true}}}}");
    assert_eq!(state(&c, &ship, "ship"), ON);
}

#[test]
fn a_workspace_link_to_another_folder_is_not_searched() {
    let f = Fixture::new();
    f.home("dev/pack/skills/lint/SKILL.md", &named("lint"));
    let pack = ".openclaw/workspace/.openclaw/extensions/pack";
    f.link(&f.path("dev/pack"), pack);
    let c = with_config(&f, "{plugins:{entries:{pack:{enabled:true}}}}");
    // Workspace links can't point outside the workspace, so only the directory's own row appears.
    let pack = format!("~/{pack}");
    assert_eq!(paths(&c), [CONFIG, pack.as_str()]);
    assert_eq!(
        state(&c, &pack, "pack"),
        "Unconfirmed / Link outside authorized scope"
    );
}

#[test]
fn copies_with_the_same_id_follow_the_configured_one() {
    let f = Fixture::new();
    claude(&f, "pack", "");
    let shared = put(&f, "pack/skills/lint/SKILL.md", &named("lint"));
    f.home("dev/pack/.claude-plugin/plugin.json", r#"{"name":"pack"}"#);
    f.home("dev/pack/skills/lint/SKILL.md", &named("lint"));
    let c = with_config(&f, "{plugins:{load:{paths:['~/dev/pack']}}}");
    let winner = "~/dev/pack/.claude-plugin/plugin.json";
    assert_eq!(state(&c, "~/dev/pack/skills/lint/SKILL.md", "lint"), ON);
    // Contents of the unused copy also point to the selected plugin.
    assert_eq!(
        result(&c, &shared, "lint"),
        ("Overridden", "Higher priority", Some(winner))
    );
    // Two copies in the configuration directory share an ID. Check the records to see which was
    // installed with a command.
    let again = put(&f, "copy/.claude-plugin/plugin.json", r#"{"name":"pack"}"#);
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &again, "pack"), "Unconfirmed / Runtime required");
    assert_eq!(state(&c, &shared, "lint"), "Unconfirmed / Runtime required");
}

#[test]
fn each_declared_plugin_entry_needs_its_own_runtime_file() {
    let f = Fixture::new();
    let path = native(&f, "weather", "");
    put(
        &f,
        "weather/package.json",
        r#"{"openclaw":{"extensions":["missing.js"]}}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "weather"), "Disabled / Missing entry");
    put(
        &f,
        "weather/package.json",
        r#"{"openclaw":{"extensions":["./index.js","./src/second.js","./absent.js"]}}"#,
    );
    put(&f, "weather/src/second.js", "");
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "weather/index"), ON);
    assert_eq!(state(&c, &path, "weather/second"), ON);
    assert_eq!(
        state(&c, &path, "weather/absent"),
        "Disabled / Missing entry"
    );
    put(
        &f,
        "weather/package.json",
        r#"{"openclaw":{"extensions":["./source.ts"],"runtimeExtensions":["./index.js"]}}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "weather"), ON);
}

#[cfg(unix)]
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "only changes permissions on fixtures in the temporary home directory"
)]
fn plugin_directory_and_entry_must_not_be_world_writable() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let path = native(&f, "unsafe", r#","skills":["./skills"]"#);
    let lint = put(&f, "unsafe/skills/lint/SKILL.md", &named("lint"));
    let mode = |file: &str, mode| {
        std::fs::set_permissions(
            f.path(&format!("{EXTENSIONS}/unsafe/{file}")),
            std::fs::Permissions::from_mode(mode),
        )
        .unwrap()
    };
    mode("", 0o777);
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "unsafe"), "Disabled / Unsafe permissions");
    assert_eq!(state(&c, &lint, "lint"), "Disabled / Unsafe permissions");
    mode("", 0o775);
    mode("index.js", 0o666);
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "unsafe"), "Disabled / Unsafe permissions");
    mode("index.js", 0o664);
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &path, "unsafe"), ON);
}

#[test]
fn a_claude_bundle_supplies_defaults_without_exposing_shell_settings() {
    let f = Fixture::new();
    let first = put(
        &f,
        "alpha/settings.json",
        r#"{"transport":"sse","shellPath":"ignored","thinkingBudgets":{"low":1},"mcpServers":{"docs":{"command":"lookup"}}}"#,
    );
    let manifest = claude(&f, "beta", "");
    let last = put(
        &f,
        "beta/settings.json",
        r#"{"transport":"auto","shellCommandPrefix":"ignored","thinkingBudgets":{"high":3},"other":1}"#,
    );
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &first, "alpha"), ON);
    assert_eq!(state(&c, &first, "mcpServers"), "Disabled / Not read");
    assert_eq!(state(&c, &first, "shellPath"), "Disabled / Not read");
    assert_eq!(
        state(&c, &last, "shellCommandPrefix"),
        "Disabled / Not read"
    );
    assert_eq!(state(&c, &last, "other"), "Declared / Loading not checked");
    assert_eq!(
        result(&c, &first, "transport"),
        ("Overridden", "Higher priority", Some(last.as_str()))
    );
    assert_eq!(
        result(&c, &last, "transport"),
        ("Selected", "Higher priority", Some(first.as_str()))
    );
    assert_eq!(
        result(&c, &first, "thinkingBudgets"),
        ("Selected", "Merged", Some(last.as_str()))
    );
    assert_eq!(
        result(&c, &last, "thinkingBudgets"),
        ("Selected", "Merged", Some(first.as_str()))
    );
    let c = with_config(&f, &without("beta"));
    assert_eq!(state(&c, &manifest, "beta"), OFF);
    assert_eq!(state(&c, &first, "transport"), ON);
    assert_eq!(state(&c, &last, "transport"), OFF);
    put(&f, "beta/settings.json", "{transport:'sse'}");
    let c = with_config(&f, "{}");
    assert_eq!(state(&c, &first, "transport"), ON);
    assert_eq!(
        state(&c, &last, "settings.json"),
        "Invalid / Malformed file"
    );
}

#[test]
fn bundle_server_switch_applies_after_the_manifest_overrides_the_file() {
    let f = Fixture::new();
    let manifest = claude(
        &f,
        "a",
        r#","mcpServers":{"docs":{"enabled":false},"other":{"enabled":true}}"#,
    );
    let first = put(
        &f,
        "a/.mcp.json",
        r#"{"mcpServers":{"docs":{"command":"docs"},"other":{"command":"run","enabled":false}}}"#,
    );
    claude(&f, "b", "");
    let second = put(
        &f,
        "b/.mcp.json",
        r#"{"mcpServers":{"docs":{"command":"safe"}}}"#,
    );
    let c = with_config(&f, "{}");
    for file in [&first, &manifest] {
        assert_eq!(result(&c, file, "docs").0, "Disabled");
        assert_eq!(result(&c, file, "other").0, "Selected");
    }
    assert_eq!(result(&c, &second, "docs").0, "Selected");
}

//! Checks file sources for each Codex kind, setup detection, and which local credential details can
//! appear.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    CommandRules, ConfigKey, Detail, FileRole, Group, Hook, HookOff, Item, KindId, Language,
    LoginEvidence, MarkKind, McpOff, McpServer, Plugin, PluginState, Provider, Setup, SetupHow,
    Skill, Source, Subagent, Tool, ToolId, UseHow, UseState,
};
use layerglass_core::search::{file_search_setups, read_query, search};
use layerglass_core::{Scan, change_matters, is_tool_folder, scan};

const SECRET_TOKEN: &str = "tok_abcdefgh12345678";

fn tool(s: &Scan) -> &Tool {
    s.report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .expect("Codex")
}

fn setup(s: &Scan) -> &Setup {
    &tool(s).setups[0]
}

fn items(s: &Scan, id: KindId) -> &[Item] {
    &setup(s)
        .kinds
        .iter()
        .find(|k| k.id == id)
        .expect("kind")
        .items
}

fn item<'a>(s: &'a Scan, id: KindId, name: &str) -> &'a Item {
    items(s, id)
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn names(s: &Scan, id: KindId) -> Vec<String> {
    items(s, id).iter().map(|i| i.name.clone()).collect()
}

fn skill(i: &Item) -> &Skill {
    let Detail::Skill(k) = &i.detail else {
        panic!("not a skill")
    };
    k
}

fn server(i: &Item) -> &McpServer {
    let Detail::McpServer(m) = &i.detail else {
        panic!("not a server")
    };
    m
}

fn key(i: &Item) -> &ConfigKey {
    let Detail::ConfigKey(k) = &i.detail else {
        panic!("not a key")
    };
    k
}

fn plugin(i: &Item) -> &Plugin {
    let Detail::Plugin(p) = &i.detail else {
        panic!("not a plugin")
    };
    p
}

fn hook(i: &Item) -> &Hook {
    let Detail::Hook(h) = &i.detail else {
        panic!("not a hook")
    };
    h
}

fn file_id(s: &Scan, name: &str) -> String {
    s.report()
        .files
        .iter()
        .find(|m| m.path.ends_with(name))
        .unwrap_or_else(|| panic!("no file {name}"))
        .id
        .clone()
}

/// Creates a temporary configuration directory with files that identify Codex.
fn codex_home() -> Fixture {
    let f = Fixture::new();
    f.home(".codex/config.toml", "model = \"gpt\"\n");
    f
}

#[test]
fn the_override_file_replaces_agents_md_and_an_at_sign_imports_nothing() {
    let f = codex_home();
    f.home(".codex/AGENTS.md", "# Base\n");
    let s = scan(&f.roots);
    assert_eq!(names(&s, KindId::CodexInstructions), ["AGENTS.md"]);
    let Detail::Memory(m) = &items(&s, KindId::CodexInstructions)[0].detail else {
        panic!("not an instruction file");
    };
    assert_eq!(m.hint.as_deref(), Some("Base"));

    f.home(".codex/AGENTS.override.md", "# Now\n\n@notes/policy.md\n");
    let s = scan(&f.roots);
    assert_eq!(names(&s, KindId::CodexInstructions), ["AGENTS.override.md"]);
    let id = file_id(&s, "AGENTS.override.md");
    let view = s.read_file(&id).expect("view");
    assert!(!view.marks.iter().any(|m| m.kind == MarkKind::Import));
    // The lower-priority file is still on disk. The report should identify the other file as
    // effective.
    let base = file_id(&s, "/AGENTS.md");
    let listed = setup(&s)
        .files
        .iter()
        .find(|x| x.file == base)
        .expect("listed");
    assert!(listed.idle);

    // Keep the empty override file in the list and mark it as currently unloaded.
    f.home(".codex/AGENTS.override.md", "  \n");
    let s = scan(&f.roots);
    assert_eq!(names(&s, KindId::CodexInstructions), ["AGENTS.md"]);
    let empty = file_id(&s, "AGENTS.override.md");
    let listed = |id: &str| {
        setup(&s)
            .files
            .iter()
            .find(|x| x.file == id)
            .expect("listed")
            .idle
    };
    assert!(listed(&empty));
    assert!(!listed(&file_id(&s, "/AGENTS.md")));
}

#[test]
fn memory_folders_list_what_they_hold_without_git() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "[features]\nmemories = true\n[memories]\nuse_memories = false\n",
    );
    f.home(".codex/memories/MEMORY.md", "# M\n");
    f.home(".codex/memories/rollout_summaries/a.md", "# A\n");
    f.home(".codex/memories/.git/HEAD", "ref\n");
    f.home(".codex/memories_v2/memory_summary.md", "- s\n");
    let s = scan(&f.roots);
    assert_eq!(
        names(&s, KindId::CodexMemories),
        ["memories", "memories_v2"]
    );
    let Detail::Memories(m) = &item(&s, KindId::CodexMemories, "memories").detail else {
        panic!("not memories");
    };
    assert_eq!(m.folder.files, 2);
    let switches: Vec<&str> = m.switches.iter().map(|u| u.text.as_str()).collect();
    assert_eq!(
        switches,
        ["features.memories = true", "memories.use_memories = false"]
    );
    assert!(m.switches.iter().all(|u| u.item.is_some()));
}

#[test]
fn a_registered_memory_directory_opens_when_the_preview_contains_no_file() {
    let f = codex_home();
    for n in 0..64 {
        std::fs::create_dir_all(f.path(&format!(".codex/memories/early-{n:02}"))).unwrap();
    }
    f.home(".codex/memories/zz-note.md", "late note");
    std::fs::create_dir_all(f.path(".codex/memories_v2")).unwrap();

    let s = scan(&f.roots);
    for name in ["memories", "memories_v2"] {
        let record = item(&s, KindId::CodexMemories, name);
        let Detail::Memories(memory) = &record.detail else {
            panic!("memories")
        };
        assert_eq!(record.file, memory.folder.id);
        assert_eq!(memory.folder.files, 0);
        let page = s.directory_page(&memory.folder.id, 0).unwrap();
        if name == "memories" {
            let note = page
                .rows
                .iter()
                .find(|row| row.name == "zz-note.md")
                .unwrap();
            assert!(note.report_file.is_none());
            assert_eq!(s.file_page(&note.id, 0, false).unwrap().text, "late note");
        } else {
            assert!(page.rows.is_empty());
        }
    }
}

#[test]
fn skills_come_from_their_places_with_old_forms_apart() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "[[skills.config]]\nname = \"quiet\"\nenabled = false\n[[skills.config]]\nname = \"back\"\nenabled = false\n[[skills.config]]\nname = \"back\"\nenabled = true\n",
    );
    f.home(
        ".agents/skills/deploy/SKILL.md",
        "---\nname: ship\ndescription: Ships it\nmetadata: x\n---\n# Deploy\n",
    );
    f.home(".agents/skills/deploy/refs/a.md", "# A\n");
    f.home(".agents/skills/quiet/SKILL.md", "---\nname: quiet\n---\n");
    f.home(".agents/skills/back/SKILL.md", "---\nname: back\n---\n");
    f.home(".agents/skills/no-skill-file/notes.md", "# N\n");
    f.home(".codex/skills/old/SKILL.md", "---\nname: old\n---\n");
    f.home(
        ".codex/prompts/draftpr.md",
        "---\ndescription: Draft a PR\nargument-hint: FILES=<paths>\n---\nDo it.\n",
    );
    f.home(".codex/prompts/nested/skipped.md", "# no\n");
    f.system("etc/codex/skills/team/SKILL.md", "---\nname: team\n---\n");
    let s = scan(&f.roots);
    let mut all = names(&s, KindId::CodexSkills);
    all.sort();
    assert_eq!(all, ["back", "draftpr", "old", "quiet", "ship", "team"]);
    let ship = item(&s, KindId::CodexSkills, "ship");
    assert_eq!(skill(ship).command, "$ship");
    assert_eq!(skill(ship).description.as_deref(), Some("Ships it"));
    assert_eq!(skill(ship).fields[0].name, "metadata");
    assert_eq!(skill(ship).folder.as_ref().map(|d| d.files), Some(2));
    assert_eq!(ship.group, Group::Plain);
    assert_eq!(
        item(&s, KindId::CodexSkills, "old").group,
        Group::CodexOldSkills
    );
    assert_eq!(
        item(&s, KindId::CodexSkills, "team").source,
        Source::Managed
    );
    let prompt = item(&s, KindId::CodexSkills, "draftpr");
    assert_eq!(prompt.group, Group::CodexPrompts);
    assert_eq!(skill(prompt).command, "/prompts:draftpr FILES=<paths>");
    // When disabling a skill by name, the last setting for that name takes precedence.
    assert_eq!(
        skill(item(&s, KindId::CodexSkills, "quiet"))
            .visibility
            .as_deref(),
        Some("off")
    );
    assert_eq!(
        skill(item(&s, KindId::CodexSkills, "back")).visibility,
        None
    );
}

fn plugin_fixture(f: &Fixture) {
    f.home(
        ".codex/config.toml",
        r#"
[plugins."on@market"]
enabled = true

[plugins."off@market"]
enabled = false

[plugins."gone@market"]
enabled = true

[plugins."on@market".mcp_servers.quiet]
enabled = false
"#,
    );
    // Old and new versions coexist in separate directories.
    f.home(
        ".codex/plugins/cache/market/on/1.9.0/.codex-plugin/plugin.json",
        r#"{ "name": "on", "version": "1.9.0" }"#,
    );
    f.home(
        ".codex/plugins/cache/market/on/1.10.0/.codex-plugin/plugin.json",
        r#"{ "name": "on", "version": "1.10.0", "description": "It's on", "author": "OpenAI", "skills": "./extras/" }"#,
    );
    f.home(
        ".codex/plugins/cache/market/on/1.10.0/extras/pr/SKILL.md",
        "---\nname: pr-review\n---\n",
    );
    f.home(
        ".codex/plugins/cache/market/on/1.10.0/mcp.json",
        r#"{ "mcpServers": { "github": { "url": "https://x/mcp" }, "quiet": { "command": "q" } } }"#,
    );
    f.home(
        ".codex/plugins/cache/market/on/1.10.0/hooks/hooks.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "$PLUGIN_ROOT/run.sh" } ] } ] } }"#,
    );
    f.home(
        ".codex/plugins/cache/market/on/1.10.0/run.sh",
        "#!/bin/sh\n",
    );
    f.home(
        ".codex/plugins/cache/market/off/1.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "off", "version": "1.0.0" }"#,
    );
    f.home(
        ".codex/plugins/cache/market/off/1.0.0/skills/hidden/SKILL.md",
        "---\nname: hidden\n---\n",
    );
    f.home(
        ".codex/plugins/cache/other/quiet/2.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "quiet", "version": "2.0.0" }"#,
    );
}

#[test]
fn a_plugin_table_without_enabled_shows_its_header_as_the_switch() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[plugins.\"bare@market\".mcp_servers.quiet]\nenabled = false\n",
    );
    f.home(
        ".codex/plugins/cache/market/bare/1.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "bare", "version": "1.0.0" }"#,
    );
    let s = scan(&f.roots);
    let bare = plugin(item(&s, KindId::CodexPlugins, "bare"));
    assert_eq!(bare.state, PluginState::On);
    assert_eq!(bare.switches[0].text, "[plugins.\"bare@market\"]");
}

#[test]
fn plugins_say_whether_they_are_on_and_only_those_on_bring_anything() {
    let f = Fixture::new();
    plugin_fixture(&f);
    let s = scan(&f.roots);
    let state = |name: &str| plugin(item(&s, KindId::CodexPlugins, name)).state;
    assert_eq!(state("on"), PluginState::On);
    assert_eq!(state("off"), PluginState::Off);
    assert_eq!(state("gone"), PluginState::Missing);
    assert_eq!(state("quiet"), PluginState::NoSwitch);
    assert_eq!(names(&s, KindId::CodexPlugins).len(), 4);
    let on = plugin(item(&s, KindId::CodexPlugins, "on"));
    assert_eq!(on.version.as_deref(), Some("1.10.0"));
    assert_eq!(on.description.as_deref(), Some("It's on"));
    assert_eq!(on.fields[0].name, "author");
    assert_eq!(on.marketplace, "market");
    assert_eq!(on.switches[0].text, "enabled = true");
    // Read components from the locations in enabled plugins' manifests. Disabled plugins contribute
    // no components.
    let skills = names(&s, KindId::CodexSkills);
    assert_eq!(skills, ["on:pr-review"]);
    let review = item(&s, KindId::CodexSkills, "on:pr-review");
    assert_eq!(review.source, Source::Plugin);
    assert_eq!(
        review.plugin.as_deref(),
        Some(item(&s, KindId::CodexPlugins, "on").id.as_str())
    );
    assert_eq!(
        server(item(&s, KindId::CodexMcp, "github")).transport,
        "http"
    );
    assert_eq!(
        server(item(&s, KindId::CodexMcp, "quiet")).off,
        Some(McpOff::PluginDisabled)
    );
    let run = hook(&items(&s, KindId::CodexHooks)[0]);
    assert_eq!(run.uses[0].state, UseState::Found);
    // List files in plugin directories and mark those from disabled plugins as currently unloaded.
    let off_skill = file_id(&s, "off/1.0.0/skills/hidden/SKILL.md");
    let listed = setup(&s)
        .files
        .iter()
        .find(|x| x.file == off_skill)
        .expect("listed");
    assert!(listed.idle);
    // The table row keeps a reference to the object it controls.
    let row = item(&s, KindId::CodexConfig, "plugins");
    assert_eq!(
        key(row)
            .uses
            .iter()
            .filter(|u| u.how == UseHow::Has)
            .count(),
        3
    );
}

#[test]
fn mcp_servers_keep_their_secrets_masked() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        &format!(
            r#"
[mcp_servers.docs]
command = "npx"
args = ["-y", "docs", "--api-key", "{SECRET_TOKEN}"]
startup_timeout_sec = 20
env = {{ API_TOKEN = "{SECRET_TOKEN}", MODE = "fast" }}

[mcp_servers.remote]
url = "https://mcp.example/x"
http_headers = {{ "X-Region" = "{SECRET_TOKEN}" }}
bearer_token_env_var = "REMOTE_TOKEN"
enabled = false
"#
        ),
    );
    let s = scan(&f.roots);
    let docs = server(item(&s, KindId::CodexMcp, "docs"));
    assert_eq!(docs.transport, "stdio");
    assert!(
        docs.command
            .as_ref()
            .is_some_and(|c| c.starts_with("npx -y docs"))
    );
    assert_eq!(docs.fields[0].name, "startup_timeout_sec");
    let remote = server(item(&s, KindId::CodexMcp, "remote"));
    assert_eq!(remote.url.as_deref(), Some("https://mcp.example/x"));
    assert_eq!(remote.off, Some(McpOff::Disabled));
    assert!(remote.headers.is_some());
    let report = format!("{:?}", s.report());
    assert!(!report.contains(SECRET_TOKEN), "a secret in the report");
    let view = s
        .read_file(&file_id(&s, ".codex/config.toml"))
        .expect("view");
    assert!(
        !view.text.contains(SECRET_TOKEN),
        "a secret in the whole file"
    );
}

#[test]
fn headers_of_anything_that_connects_stay_masked() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        &format!(
            r#"
[model_providers.proxy]
base_url = "https://gw.example.com"
http_headers = {{ X-Proxy-Key = "{SECRET_TOKEN}" }}

[otel.exporter.otlp-http]
endpoint = "https://otel.example.com"
headers = {{ x-honeycomb-team = "{SECRET_TOKEN}" }}
"#
        ),
    );
    let s = scan(&f.roots);
    assert!(!format!("{:?}", s.report()).contains(SECRET_TOKEN));
    let view = s
        .read_file(&file_id(&s, ".codex/config.toml"))
        .expect("view");
    assert!(!view.text.contains(SECRET_TOKEN));
}

#[test]
fn the_default_does_not_activate_a_cached_unregistered_plugin() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "[plugins._default]\nenabled = true\n\n[plugins.\"own@market\"]\nenabled = false\n",
    );
    f.home(
        ".codex/plugins/cache/market/own/1.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "own" }"#,
    );
    f.home(
        ".codex/plugins/cache/market/other/1.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "other" }"#,
    );
    let s = scan(&f.roots);
    let state = |name: &str| plugin(item(&s, KindId::CodexPlugins, name)).state;
    assert_eq!(state("own"), PluginState::Off);
    assert_eq!(state("other"), PluginState::NoSwitch);
    assert_eq!(names(&s, KindId::CodexPlugins).len(), 2);
}

#[test]
fn the_older_name_of_the_hooks_switch_counts_too() {
    let f = codex_home();
    f.home(".codex/config.toml", "[features]\ncodex_hooks = false\n");
    f.home(
        ".codex/hooks.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "x" } ] } ] } }"#,
    );
    let s = scan(&f.roots);
    assert_eq!(
        hook(&items(&s, KindId::CodexHooks)[0]).off,
        Some(HookOff::FeatureOff)
    );
}

#[test]
fn the_skills_it_comes_with_stand_apart_and_can_be_turned_off_together() {
    let f = codex_home();
    f.home(
        ".codex/skills/.system/skill-creator/SKILL.md",
        "---\nname: skill-creator\n---\n",
    );
    let s = scan(&f.roots);
    let bundled = item(&s, KindId::CodexSkills, "skill-creator");
    assert_eq!(bundled.group, Group::CodexBundledSkills);
    assert_eq!(skill(bundled).visibility, None);
    // Use the machine-wide switch unless the user explicitly sets a value, which takes precedence.
    f.system(
        "etc/codex/config.toml",
        "[skills.bundled]\nenabled = false\n",
    );
    let visibility = |s: &layerglass_core::Scan| {
        skill(item(s, KindId::CodexSkills, "skill-creator"))
            .visibility
            .clone()
    };
    assert_eq!(visibility(&scan(&f.roots)).as_deref(), Some("off"));
    f.home(".codex/config.toml", "[skills.bundled]\nenabled = true\n");
    assert_eq!(visibility(&scan(&f.roots)), None);
    f.home(".codex/config.toml", "[skills.bundled]\nenabled = false\n");
    assert_eq!(visibility(&scan(&f.roots)).as_deref(), Some("off"));
    // Managed configuration takes precedence over user configuration.
    f.system(
        "etc/codex/managed_config.toml",
        "[skills.bundled]\nenabled = true\n",
    );
    assert_eq!(visibility(&scan(&f.roots)), None);
}

#[test]
fn a_relative_path_in_a_config_file_is_read_from_that_files_folder() {
    let f = codex_home();
    f.system(
        "etc/codex/config.toml",
        "model_instructions_file = \"base.md\"\n",
    );
    f.system("etc/codex/base.md", "# Base\n");
    let s = scan(&f.roots);
    let row = items(&s, KindId::CodexConfig)
        .iter()
        .find(|i| i.name == "model_instructions_file")
        .expect("the row");
    assert_eq!(key(row).uses[0].state, UseState::Found);
}

#[test]
fn an_agent_must_say_what_it_is_and_some_settings_in_it_do_not_count() {
    let f = codex_home();
    f.home(
        ".codex/agents/reviewer.toml",
        "name = \"reviewer\"\ndescription = \"Reviews\"\ndeveloper_instructions = \"\"\"\nRead only.\n\"\"\"\nmodel = \"gpt\"\nsandbox_mode = \"read-only\"\n",
    );
    f.home(
        ".codex/agents/thin.toml",
        "name = \"thin\"\ndescription = \"No body\"\n",
    );
    f.home(".codex/agents/broken.toml", "name = [\n");
    let s = scan(&f.roots);
    let agent = |i: &'_ Item| -> Subagent {
        let Detail::Subagent(a) = &i.detail else {
            panic!("not an agent")
        };
        a.clone()
    };
    let reviewer = agent(item(&s, KindId::CodexSubagents, "reviewer"));
    assert_eq!(reviewer.description.as_deref(), Some("Reviews"));
    assert_eq!(reviewer.fields.len(), 2);
    assert_eq!(reviewer.fields[0].name, "model");
    assert!(
        reviewer
            .fields
            .iter()
            .any(|field| field.name == "sandbox_mode"
                && field.ignored == Some(layerglass_core::model::FieldOff::MainSession))
    );
    assert_eq!(reviewer.skip, None);
    assert!(
        agent(item(&s, KindId::CodexSubagents, "thin"))
            .skip
            .is_some()
    );
    let kind = setup(&s)
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexSubagents)
        .expect("kind");
    assert_eq!(kind.unread.len(), 1);
}

#[test]
fn hooks_from_every_place_load_and_the_feature_switch_marks_them() {
    let f = codex_home();
    f.home(
        ".codex/hooks.json",
        r#"{ "description": "Mine", "hooks": { "SessionStart": [ { "matcher": "startup", "hooks": [
          { "type": "command", "command": "~/.codex/hooks/start.sh", "timeout": 30 } ] } ] } }"#,
    );
    f.home(".codex/hooks/start.sh", "#!/bin/sh\n");
    f.home(
        ".codex/config.toml",
        r#"
[features]
hooks = false

[[hooks.PreToolUse]]
matcher = "Bash"
[[hooks.PreToolUse.hooks]]
type = "command"
command = "guard"

[hooks.state."abc"]
trusted_hash = "sha"
"#,
    );
    let s = scan(&f.roots);
    let hooks = items(&s, KindId::CodexHooks);
    assert_eq!(hooks.len(), 2);
    let start = hook(&hooks[0]);
    assert_eq!(start.event, "SessionStart");
    assert_eq!(start.matcher.as_deref(), Some("startup"));
    assert_eq!(start.description.as_deref(), Some("Mine"));
    assert_eq!(start.uses[0].state, UseState::Found);
    assert_eq!(start.fields[0].name, "timeout");
    let inline = hook(&hooks[1]);
    assert_eq!(inline.event, "PreToolUse");
    assert_eq!(hooks[1].lines.map(|l| l.from), Some(7));
    assert!(
        hooks
            .iter()
            .all(|i| hook(i).off == Some(HookOff::FeatureOff))
    );
}

#[test]
fn rules_are_listed_by_file_with_what_each_decides() {
    let f = codex_home();
    f.home(
        ".codex/rules/default.rules",
        "prefix_rule(pattern = [\"cargo\", \"test\"], decision = \"allow\")\nprefix_rule(pattern = [\"git\", \"push\"], decision = \"prompt\", justification = \"Look first\")\nprefix_rule(pattern = [\"rm\", \"-rf\"], decision = \"forbidden\")\n",
    );
    f.home(".codex/rules/notes.txt", "not rules\n");
    let s = scan(&f.roots);
    assert_eq!(names(&s, KindId::CodexRules), ["default.rules"]);
    let Detail::CommandRules(CommandRules {
        allow,
        prompt,
        forbidden,
    }) = &items(&s, KindId::CodexRules)[0].detail
    else {
        panic!("not rules");
    };
    assert_eq!(allow[0].pattern, "cargo test");
    assert_eq!(prompt[0].justification.as_deref(), Some("Look first"));
    assert_eq!(forbidden[0].pattern, "rm -rf");
}

#[test]
fn a_rule_with_a_decision_the_docs_dont_have_is_not_listed_as_allowed() {
    let f = codex_home();
    f.home(
        ".codex/rules/default.rules",
        "prefix_rule(pattern = [\"rm\", \"-rf\"], decision = \"deny\")\nprefix_rule(pattern = [\"ls\"])\n",
    );
    let s = scan(&f.roots);
    let Detail::CommandRules(CommandRules {
        allow,
        prompt,
        forbidden,
    }) = &items(&s, KindId::CodexRules)[0].detail
    else {
        panic!("not rules");
    };
    // Group rules with no decision under allow. Rules with the unrecognized decision `deny` belong
    // to no decision group.
    let allowed: Vec<&str> = allow.iter().map(|rule| rule.pattern.as_str()).collect();
    assert_eq!(allowed, ["ls"]);
    assert!(prompt.is_empty() && forbidden.is_empty());
}

#[test]
fn each_key_is_a_row_under_its_banner_and_named_things_are_one_row() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        r#"model = "gpt"
notify = ["python3", "/nowhere/notify.py"]
model_instructions_file = "instructions.md"
mystery = 1

[sandbox_workspace_write]
network_access = true

[mcp_servers.one]
command = "x"

[mcp_servers.two]
command = "y"

[projects."/a/b"]
trust_level = "trusted"
"#,
    );
    f.home(".codex/instructions.md", "# I\n");
    f.home(".codex/fast.config.toml", "model = \"small\"\n");
    f.home(".codex/other.toml", "not = \"a profile\"\n");
    let s = scan(&f.roots);
    let rows = names(&s, KindId::CodexConfig);
    assert_eq!(
        rows,
        [
            "model",
            "notify",
            "model_instructions_file",
            "mystery",
            "sandbox_workspace_write.network_access",
            "mcp_servers",
            "projects",
            "model",
        ]
    );
    let model = item(&s, KindId::CodexConfig, "model");
    assert_eq!(key(model).doc_key.as_deref(), Some("model"));
    assert_eq!(key(model).topic.as_deref(), Some("models"));
    assert_eq!(model.lines.map(|l| l.from), Some(1));
    let mystery = item(&s, KindId::CodexConfig, "mystery");
    assert_eq!(key(mystery).doc_key, None);
    assert_eq!(key(mystery).topic, None);
    // Mark missing files referenced by commands. Configuration keys that name existing files can
    // link to them.
    let notify = key(item(&s, KindId::CodexConfig, "notify"));
    assert_eq!(notify.uses[0].how, UseHow::Argument);
    assert_eq!(notify.uses[0].state, UseState::Missing);
    let picked = key(item(&s, KindId::CodexConfig, "model_instructions_file"));
    assert_eq!(picked.uses[0].state, UseState::Found);
    // A single row holds all named entries in a table.
    let servers = key(item(&s, KindId::CodexConfig, "mcp_servers"));
    assert_eq!(servers.value.count, 2);
    assert_eq!(servers.uses.len(), 2);
    // Each configuration file gets its own card. Profiles carry the corresponding source role.
    let kind = setup(&s)
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexConfig)
        .expect("kind");
    assert_eq!(kind.files.len(), 2);
    let meta = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "fast.config.toml")
        .expect("meta");
    assert_eq!(meta.role, Some(FileRole::CodexProfile));
    assert!(!s.report().files.iter().any(|m| m.name == "other.toml"));
}

#[test]
fn a_whole_config_file_labels_its_keys_and_a_broken_one_says_where() {
    let f = codex_home();
    let path = f.home(
        ".codex/config.toml",
        "model = \"gpt\"\n[tui]\ntheme = \"dark\"\n",
    );
    let s = scan(&f.roots);
    let view = s
        .read_file(&file_id(&s, ".codex/config.toml"))
        .expect("view");
    let labels: Vec<(u32, Option<&str>)> = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Key)
        .map(|m| (m.line, m.key.as_deref()))
        .collect();
    assert_eq!(labels, [(1, Some("model")), (3, Some("tui.theme"))]);
    assert!(
        view.marks
            .iter()
            .filter(|m| m.kind == MarkKind::Key)
            .all(|m| m.item.is_some())
    );

    std::fs::write(&path, "model = \"gpt\"\n[tui\n").expect("write");
    let s = scan(&f.roots);
    let meta = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "config.toml")
        .expect("meta");
    assert_eq!(meta.error.as_ref().map(|e| e.line), Some(2));
    assert!(items(&s, KindId::CodexConfig).is_empty());
    let view = s.read_file(&meta.id).expect("view");
    assert!(view.marks.iter().any(|m| m.kind == MarkKind::Error));
}

#[test]
fn a_table_the_reference_documents_only_through_its_keys_is_not_called_undocumented() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "model = \"gpt\"\nmystery = 1\n[model_providers.local]\nname = \"Local\"\n",
    );
    let s = scan(&f.roots);
    // The list row should indicate that the official reference lists subkeys under this name.
    let rows = items(&s, KindId::CodexConfig);
    let providers = rows
        .iter()
        .find(|i| i.name.starts_with("model_providers"))
        .expect("model_providers row");
    assert!(key(providers).doc_key.is_some() || key(providers).documented_below);
    // In the full file, undocumented keys get the "Not in the docs" label. Documented table names
    // shouldn't get it.
    let view = s
        .read_file(&file_id(&s, ".codex/config.toml"))
        .expect("view");
    let undocumented: Vec<u32> = view
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Key && m.key.is_none())
        .map(|m| m.line)
        .collect();
    assert_eq!(undocumented, [2]);
}

/// Creates a test token whose readable payload names the plan. The signature segment holds the
/// fictional secret.
fn token_with_plan() -> String {
    // {"https://api.openai.com/auth":{"chatgpt_plan_type":"plus"},"email":"a@b.c"}
    format!(
        "header.{}.{SECRET_TOKEN}",
        "eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOnsiY2hhdGdwdF9wbGFuX3R5cGUiOiJwbHVzIn0sImVtYWlsIjoiYUBiLmMifQ"
    )
}

#[test]
fn the_login_gives_an_email_and_a_plan_and_keeps_every_credential_private() {
    let f = codex_home();
    f.home(
        ".codex/auth.json",
        &format!(
            r#"{{ "auth_mode": "chatgpt", "OPENAI_API_KEY": null, "tokens": {{ "id_token": "{}", "access_token": "{SECRET_TOKEN}" }} }}"#,
            token_with_plan()
        ),
    );
    let s = scan(&f.roots);
    assert_eq!(
        setup(&s).provider,
        Some(Provider::AccountRecord {
            plan: Some("ChatGPT Plus".to_owned())
        })
    );
    assert_eq!(
        setup(&s).login,
        Some(LoginEvidence::Saved {
            method: Provider::AccountRecord {
                plan: Some("ChatGPT Plus".to_owned())
            },
            email: Some("a@b.c".to_owned()),
            source: "~/.codex/auth.json".to_owned(),
        })
    );
    // Register the local filename. Return credential contents only when the user explicitly chooses
    // to view that file.
    let file = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "auth.json")
        .unwrap();
    assert_eq!(file.state, layerglass_core::model::FileState::PrivateText);
    assert!(setup(&s).files.iter().any(|entry| entry.file == file.id));
    assert!(s.read_file(&file.id).unwrap().text.is_empty());
    let masked = s.file_page(&file.id, 0, false).unwrap();
    assert!(masked.masked);
    assert!(!masked.text.contains(SECRET_TOKEN));
    assert!(
        s.file_page(&file.id, 0, true)
            .unwrap()
            .text
            .contains(SECRET_TOKEN)
    );
    let report = format!("{:?}", s.report());
    assert!(!report.contains(SECRET_TOKEN));
    let setups = vec![setup(&s).id.clone()];
    for private in [SECRET_TOKEN, "a@b.c"] {
        assert!(
            s.search_text_until(&setups, &[private.to_owned()], None, || false)
                .hits
                .is_empty()
        );
    }
}

#[test]
fn a_login_without_a_readable_plan_is_an_official_subscription_with_no_name() {
    let f = codex_home();
    f.home(
        ".codex/auth.json",
        r#"{ "auth_mode": "chatgpt", "tokens": { "id_token": "not-a-token" } }"#,
    );
    let s = scan(&f.roots);
    assert_eq!(
        setup(&s).provider,
        Some(Provider::AccountRecord { plan: None })
    );
}

#[test]
fn legacy_login_files_use_positive_evidence_without_overriding_a_declared_mode() {
    let f = codex_home();
    let read = |text: &str| {
        f.home(".codex/auth.json", text);
        setup(&scan(&f.roots)).provider.clone()
    };
    let token = token_with_plan();
    let account = Some(Provider::AccountRecord {
        plan: Some("ChatGPT Plus".to_owned()),
    });
    for mode in ["", r#""auth_mode":null,"#] {
        assert_eq!(
            read(&format!(
                r#"{{{mode}"OPENAI_API_KEY":null,"tokens":{{"id_token":"{token}"}}}}"#
            )),
            account
        );
    }
    assert_eq!(
        read(r#"{"OPENAI_API_KEY":"fixture-key","tokens":{"id_token":"old"}}"#),
        Some(Provider::ApiKey)
    );
    for invalid in [
        "{}",
        r#"{"tokens":{}}"#,
        r#"{"personal_access_token":"fixture","tokens":{"id_token":"old"}}"#,
        r#"{"tokens":{"id_token":" "}}"#,
        r#"{"auth_mode":"other","tokens":{"id_token":"old"}}"#,
        r#"{"auth_mode":false,"OPENAI_API_KEY":"fixture-key"}"#,
        r#"{"OPENAI_API_KEY":" "}"#,
    ] {
        assert_eq!(read(invalid), None);
    }
}

#[test]
fn a_keyring_or_memory_setting_does_not_activate_a_stale_file() {
    let f = codex_home();
    f.home(".codex/auth.json", r#"{"auth_mode":"chatgpt"}"#);
    for (storage, expected) in [
        ("keyring", LoginEvidence::Keyring),
        ("ephemeral", LoginEvidence::Temporary),
        ("auto", LoginEvidence::Automatic),
    ] {
        f.home(
            ".codex/config.toml",
            &format!("cli_auth_credentials_store = '{storage}'"),
        );
        let result = scan(&f.roots);
        assert_eq!(setup(&result).provider, None);
        assert_eq!(setup(&result).login.as_ref(), Some(&expected));
    }
}

#[test]
fn local_chatgpt_login_remains_visible_alongside_an_explicit_endpoint() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "openai_base_url = 'https://gateway.example.org/v1'",
    );
    f.home(
        ".codex/auth.json",
        r#"{"tokens":{"access_token":"synthetic-access","account_id":"fixture-only"}}"#,
    );
    let result = scan(&f.roots);
    let setup = setup(&result);
    assert_eq!(
        setup.provider,
        Some(Provider::Endpoint {
            host: "gateway.example.org".into()
        })
    );
    assert_eq!(
        setup.login,
        Some(LoginEvidence::Saved {
            method: Provider::AccountRecord { plan: None },
            email: None,
            source: "~/.codex/auth.json".to_owned(),
        })
    );
    let output = serde_json::to_string(result.report()).unwrap();
    for private in ["fixture-only", "synthetic-access"] {
        assert!(!output.contains(private));
    }
}

#[test]
fn who_answers_also_comes_from_the_config() {
    let f = codex_home();
    f.home(".codex/auth.json", r#"{ "auth_mode": "apikey" }"#);
    assert_eq!(setup(&scan(&f.roots)).provider, Some(Provider::ApiKey));

    f.home(
        ".codex/config.toml",
        "model_provider = \"proxy\"\n[model_providers.proxy]\nbase_url = \"https://gw.example.com/v1\"\n",
    );
    assert_eq!(
        setup(&scan(&f.roots)).provider,
        Some(Provider::Endpoint {
            host: "gw.example.com".to_owned()
        })
    );
    f.home(
        ".codex/config.toml",
        "openai_base_url = \"https://eu.example.com/v1\"\n",
    );
    assert_eq!(
        setup(&scan(&f.roots)).provider,
        Some(Provider::Endpoint {
            host: "eu.example.com".to_owned()
        })
    );
}

#[test]
fn not_installed_means_no_setup_even_when_another_tools_skills_are_there() {
    let f = Fixture::new();
    f.home(".agents/skills/shared/SKILL.md", "---\nname: shared\n---\n");
    let s = scan(&f.roots);
    assert!(!tool(&s).available());
    assert_eq!(
        tool(&s).status,
        layerglass_core::model::ToolStatus::NotFound
    );
    assert!(tool(&s).setups.is_empty());
}

#[test]
fn the_version_comes_from_where_it_is_installed() {
    let f = Fixture::new();
    f.system("opt/homebrew/Caskroom/codex/0.9.0/x", "x");
    f.system("opt/homebrew/Caskroom/codex/0.10.0/x", "x");
    let s = scan(&f.roots);
    assert_eq!(tool(&s).version.as_deref(), Some("0.10.0"));
    assert_eq!(
        tool(&s).status,
        layerglass_core::model::ToolStatus::Installed
    );
    assert!(tool(&s).available());
}

#[test]
fn configuration_and_login_evidence_have_independent_statuses() {
    use layerglass_core::model::{ProviderIssue, ToolStatus};

    let f = codex_home();
    let scanned = scan(&f.roots);
    assert_eq!(tool(&scanned).status, ToolStatus::ConfigurationOnly);
    assert_eq!(
        setup(&scanned).provider_issue,
        Some(ProviderIssue::NoRecord)
    );
    for (text, issue) in [
        ("{", ProviderIssue::Unreadable),
        (r#"{"auth_mode":"unlisted"}"#, ProviderIssue::Unknown),
    ] {
        f.home(".codex/auth.json", text);
        assert_eq!(setup(&scan(&f.roots)).provider_issue, Some(issue));
    }
    f.home(".codex/auth.json", r#"{"auth_mode":"chatgpt"}"#);
    let signed_in = scan(&f.roots);
    assert!(matches!(
        setup(&signed_in).provider,
        Some(Provider::AccountRecord { .. })
    ));
    assert_eq!(setup(&signed_in).provider_issue, None);

    let _unavailable = layerglass_core::ReadScope::new(Some(vec![
        layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        },
        layerglass_core::MountedVolume {
            path: f.path(".codex").as_os_str().as_encoded_bytes().to_vec(),
            flags: 0,
        },
    ]));
    assert_eq!(tool(&scan(&f.roots)).status, ToolStatus::Unreadable);
}

#[test]
fn a_blocked_shell_setup_is_not_reported_as_missing() {
    use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, model::ToolStatus};

    let f = Fixture::new();
    f.home(".zshrc", "export CODEX_HOME=$HOME/custom-codex\n");
    let file = f.home("custom-codex/config.toml", "model=\"sample\"\n");
    let _unavailable = ReadScope::new(Some(vec![
        MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        },
        MountedVolume {
            path: file
                .parent()
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec(),
            flags: 0,
        },
    ]));
    assert_eq!(tool(&scan(&f.roots)).status, ToolStatus::Unreadable);
}

#[test]
fn a_shell_file_can_move_the_folder_and_an_added_one_counts_when_it_is_codexs() {
    let mut f = codex_home();
    f.home(".codex-work/config.toml", "model = \"work\"\n");
    f.home(".zshrc", "export CODEX_HOME=\"$HOME/.codex-work\"\n");
    f.home("elsewhere/config.toml", "model = \"added\"\n");
    f.home("not-codex/notes.md", "# N\n");
    f.roots.added.push(f.path("elsewhere"));
    f.roots.added.push(f.path("not-codex"));
    let s = scan(&f.roots);
    let setups = &tool(&s).setups;
    let homes: Vec<&str> = setups.iter().map(|x| x.home.as_str()).collect();
    assert_eq!(homes, ["~/.codex", "~/.codex-work", "~/elsewhere"]);
    assert_eq!(
        setups[1].how,
        SetupHow::Shell {
            file: "~/.zshrc".to_owned(),
            variable: "CODEX_HOME".to_owned()
        }
    );
    assert_eq!(setups[2].how, SetupHow::Added);
    assert_eq!(setups[2].global, "~/elsewhere/config.toml");
    assert!(is_tool_folder(&f.path("elsewhere")));
    assert!(!is_tool_folder(&f.path("not-codex")));
    // A project root containing .codex is distinct from Codex's own settings directory even if the
    // root also contains config.toml.
    f.home("project/config.toml", "x = 1\n");
    f.home("project/.codex/config.toml", "x = 1\n");
    assert!(!is_tool_folder(&f.path("project")));
}

#[test]
fn only_its_configuration_is_reason_to_read_again() {
    let f = codex_home();
    f.home(".codex/history.jsonl", "{}\n");
    f.home(".codex/auth.json", "{}\n");
    f.home(".codex/skills/a/SKILL.md", "---\nname: a\n---\n");
    let s = scan(&f.roots);
    let watched = s.watch_paths();
    let matters = |rel: &str| change_matters(&watched, &f.path(rel));
    assert!(matters(".codex/config.toml"));
    assert!(matters(".codex/hooks.json"));
    assert!(matters(".codex/auth.json"));
    assert!(matters(".codex/skills/a/SKILL.md"));
    assert!(!matters(".codex/history.jsonl"));
    assert!(!matters(".codex/logs_2.sqlite"));
    assert!(matters(".codex/work.config.toml"));
}

#[test]
fn codex_hooks_resolve_only_their_own_directories() {
    let f = Fixture::new();
    f.home(".codex/run.sh", "echo ok");
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[
        {"type":"command","command":"sh $CLAUDE_CONFIG_DIR/run.sh"},
        {"type":"command","command":"sh $CODEX_HOME/run.sh"},
        {"type":"command","command":"sh $HOME/.codex/run.sh"}
    ]}]}}"#,
    );
    let s = scan(&f.roots);
    let rows = items(&s, KindId::CodexHooks);
    let foreign = &hook(&rows[0]).uses;
    assert_eq!(foreign.len(), 1);
    assert_eq!(foreign[0].state, UseState::Unavailable);
    assert!(foreign[0].file.is_none());
    for row in &rows[1..] {
        let uses = &hook(row).uses;
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].state, UseState::Found);
        assert_eq!(uses[0].text, "~/.codex/run.sh");
    }
}

#[test]
fn codex_plugin_hooks_set_both_data_and_root_aliases() {
    for (portable, data) in [
        (false, "keeper-market"),
        (
            true,
            "agent-plugins/32e67149ac3560eb0d53b81f301e8fca24d94cc7afa956e4f07e540ebf258bb7",
        ),
    ] {
        let f = Fixture::new();
        f.home(
            ".codex/config.toml",
            "[plugins.'keeper@market']\nenabled = true\n",
        );
        let root = ".codex/plugins/cache/market/keeper/1.0.0";
        let manifest = if portable {
            r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"keeper","extensions":{"com.openai":{"hooks":"./hooks/hooks.json"}}}"#
        } else {
            r#"{"name":"keeper","version":"1.0.0"}"#
        };
        let file = if portable {
            "plugin.json"
        } else {
            ".codex-plugin/plugin.json"
        };
        f.home(&format!("{root}/{file}"), manifest);
        f.home(
            &format!("{root}/hooks/hooks.json"),
            r#"{"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":"$PLUGIN_ROOT/run.sh $PLUGIN_DATA/state.sh"},
            {"type":"command","command":"$CLAUDE_PLUGIN_ROOT/run.sh $CLAUDE_PLUGIN_DATA/state.sh"}
        ]}]}}"#,
        );
        f.home(&format!("{root}/run.sh"), "#!/bin/sh\n");
        f.home(&format!("{root}/data/state.sh"), "wrong");
        f.home(&format!(".codex/plugins/data/{data}/state.sh"), "correct");
        let s = scan(&f.roots);
        let rows = items(&s, KindId::CodexHooks);
        assert_eq!(rows.len(), 2);
        for row in rows {
            let uses = &hook(row).uses;
            assert_eq!(
                uses.iter().map(|u| &u.text).collect::<Vec<_>>(),
                [
                    &format!("~/{root}/run.sh"),
                    &format!("~/.codex/plugins/data/{data}/state.sh")
                ]
            );
            assert!(uses.iter().all(|u| u.state == UseState::Found));
        }
    }
}

#[test]
fn only_a_hooks_json_file_gives_its_hooks_a_description() {
    let f = Fixture::new();
    f.home(
        ".codex/hooks.json",
        r#"{ "description": "Workspace hooks", "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "echo file" } ] } ] } }"#,
    );
    f.home(
        ".codex/config.toml",
        "description = \"not about hooks\"\n\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"echo inline\"\n",
    );
    let s = scan(&f.roots);
    let described: Vec<(&str, Option<&str>)> = items(&s, KindId::CodexHooks)
        .iter()
        .map(|i| {
            let h = hook(i);
            (h.runs.as_str(), h.description.as_deref())
        })
        .collect();
    assert_eq!(
        described,
        [
            ("echo file", Some("Workspace hooks")),
            ("echo inline", None)
        ]
    );
}

#[test]
fn a_secret_written_as_a_number_stays_out_of_the_config_rows_and_search() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "password = 73914286\nmodel = \"o3\"\n",
    );
    let s = scan(&f.roots);
    let row = item(&s, KindId::CodexConfig, "password");
    assert!(key(row).value.secret.is_some(), "the number is a secret");
    let report = serde_json::to_string(s.report()).expect("json");
    assert!(!report.contains("73914286"), "a numeric secret leaked");
    let query = read_query("73914286");
    let hits = s
        .search_text_until(
            &file_search_setups(s.report(), &[], &query),
            &query.file_words,
            None,
            || false,
        )
        .hits;
    assert!(hits.is_empty(), "file search found a numeric secret");
    assert!(
        search(s.report(), &[], &query, &hits, None, Language::En)
            .iter()
            .all(|g| g.results.is_empty()),
        "search found a numeric secret"
    );
}

#[test]
fn a_masked_provider_id_is_never_used_as_an_overview_label() {
    let f = codex_home();
    let synthetic = format!("sk-{}", "x".repeat(40));
    f.home(
        ".codex/config.toml",
        &format!("model_provider = \"{synthetic}\"\n"),
    );
    let report = scan(&f.roots);
    assert_eq!(setup(&report).provider, None);
    assert!(
        !serde_json::to_string(report.report())
            .unwrap()
            .contains(&synthetic)
    );
    f.home(".codex/config.toml", "model_provider = \"organization\"\n");
    assert_eq!(
        setup(&scan(&f.roots)).provider,
        Some(Provider::Endpoint {
            host: "organization".to_owned()
        })
    );
}

#[test]
fn an_unsafe_endpoint_summary_does_not_fall_back_to_saved_login() {
    let f = codex_home();
    f.home(".codex/auth.json", r#"{"auth_mode":"chatgpt"}"#);
    let synthetic = format!("AKIA{}", "0".repeat(16));
    f.home(
        ".codex/config.toml",
        &format!("openai_base_url=\"https://{synthetic}.invalid/\"\n"),
    );
    assert_eq!(setup(&scan(&f.roots)).provider, None);
}

#[test]
fn codex_skill_discovery_and_invocation_use_codex_rules() {
    let f = codex_home();
    let md =
        "---\ndescription: Release\nuser-invocable: false\ndisable-model-invocation: true\n---\n";
    f.home(".agents/skills/team/release/SKILL.md", md);
    f.home(".agents/skills/team/.private/SKILL.md", md);
    f.home(".agents/skills/team/manual/SKILL.md", md);
    f.home(
        ".agents/skills/team/manual/agents/openai.yaml",
        "policy:\n  allow_implicit_invocation: false\n",
    );
    f.link(&f.path(".agents/skills/team"), ".agents/skills/team/loop");
    let s = scan(&f.roots);
    let release = skill(item(&s, KindId::CodexSkills, "release"));
    assert!(!release.claude_only && !release.manual_only);
    assert!(skill(item(&s, KindId::CodexSkills, "manual")).manual_only);
    assert_eq!(items(&s, KindId::CodexSkills).len(), 2);
}

#[test]
fn incompatible_mcp_fields_point_to_the_conflicting_declaration() {
    for declaration in [
        "command = 'demo'\nhttp_headers = { X = '12345678' }",
        "url = 'https://example.org'\nargs = ['test']",
        "command = 'demo'\nauth = 'test'",
        "url = 'https://example.org'\nbearer_token = 'fixture'",
        "url = 'https://example.org'\nhttp_headers_helper = ' '",
    ] {
        let f = codex_home();
        f.home(
            ".codex/config.toml",
            &format!("[mcp_servers.test]\n{declaration}\n"),
        );
        let s = scan(&f.roots);
        let mcp = server(item(&s, KindId::CodexMcp, "test"));
        assert!(
            mcp.diagnostic
                .as_ref()
                .and_then(|d| d.written.as_ref())
                .is_some(),
            "{declaration}"
        );
        assert!(!format!("{:?}", s.report()).contains("12345678"));
    }
}

#[test]
fn header_only_layers_are_masked_in_report_and_source() {
    let f = codex_home();
    f.home(
        ".codex/config.toml",
        "[mcp_servers.remote.http_headers]\nX = '12345678'\nRegion = 'custom-marker'\n",
    );
    let s = scan(&f.roots);
    let view = s.read_file(&file_id(&s, ".codex/config.toml")).unwrap();
    for value in ["12345678", "custom-marker"] {
        assert!(!view.text.contains(value));
        assert!(!format!("{:?}", s.report()).contains(value));
    }
}

#[test]
fn unknown_account_identifier_does_not_invent_a_subscription() {
    use base64::Engine;
    let f = codex_home();
    let body = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"https://api.openai.com/auth":{"chatgpt_plan_type":"prolite"}}"#);
    f.home(
        ".codex/auth.json",
        &serde_json::json!({"auth_mode":"chatgpt","tokens":{"id_token":format!("x.{body}.y")}})
            .to_string(),
    );
    let s = scan(&f.roots);
    assert!(!format!("{:?}", s.report()).contains("Prolite"));
}

#[test]
fn codex_notify_and_mcp_do_not_expand_claude_variables() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        r#"
notify = ["sh", "${CLAUDE_CONFIG_DIR}/run.sh"]
[mcp_servers.foreign]
command = "sh"
args = ["${CLAUDE_CONFIG_DIR}/run.sh"]
[plugins."keeper@market"]
enabled = true
"#,
    );
    f.home(".codex/run.sh", "echo ok");
    let root = ".codex/plugins/cache/market/keeper/1.0.0";
    f.home(
        &format!("{root}/.codex-plugin/plugin.json"),
        r#"{"name":"keeper","version":"1.0.0"}"#,
    );
    f.home(
        &format!("{root}/.mcp.json"),
        r#"{"server":{"command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/run.sh"]}}"#,
    );
    f.home(&format!("{root}/run.sh"), "echo ok");
    let s = scan(&f.roots);
    let mcp = items(&s, KindId::CodexMcp);
    assert_eq!(mcp.len(), 2);
    let notify = item(&s, KindId::CodexConfig, "notify");
    for row in mcp.iter().chain([notify]) {
        assert_eq!(row.uses().len(), 1);
        assert_eq!(row.uses()[0].state, UseState::Unavailable, "{}", row.name);
        assert!(row.uses()[0].file.is_none());
    }
}

#[test]
fn portable_mcp_arguments_use_codex_plugin_directories_without_hook_aliases() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[plugins.'keeper@market']\nenabled = true\n",
    );
    let root = ".codex/plugins/cache/market/keeper/1.0.0";
    let data = ".codex/plugins/data/agent-plugins/32e67149ac3560eb0d53b81f301e8fca24d94cc7afa956e4f07e540ebf258bb7";
    f.home(&format!("{root}/plugin.json"), r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"keeper"}"#);
    f.home(&format!("{root}/mcp.json"), r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json","mcpServers":{
        "own":{"type":"stdio","command":"sh","args":["${PLUGIN_ROOT}/run.sh","${PLUGIN_DATA}/data.sh"]},
        "foreign":{"type":"stdio","command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/run.sh"]}
    }}"#);
    f.home(&format!("{root}/run.sh"), "echo ok");
    f.home(&format!("{data}/data.sh"), "echo ok");
    let s = scan(&f.roots);
    let own = item(&s, KindId::CodexMcp, "own").uses();
    assert_eq!(own.len(), 2);
    assert!(own.iter().all(|u| u.state == UseState::Found));
    let foreign = item(&s, KindId::CodexMcp, "foreign").uses();
    assert_eq!(foreign.len(), 1);
    assert_eq!(foreign[0].state, UseState::Unavailable);
}

#[test]
fn a_skill_switch_resolves_from_its_config_directory() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[[skills.config]]\npath='skills/demo/SKILL.md'\nenabled=false",
    );
    f.home(
        ".codex/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: Test\n---\nBody",
    );
    let s = scan(&f.roots);
    assert_eq!(
        skill(item(&s, KindId::CodexSkills, "demo"))
            .visibility
            .as_deref(),
        Some("off")
    );
}

#[test]
fn dot_codex_skills_are_discovered_in_every_project_layer_without_trust() {
    for trust in ["trusted", "untrusted"] {
        let f = Fixture::new();
        f.home(
            ".codex/config.toml",
            &format!(
                "[projects.'{}']\ntrust_level='{trust}'",
                f.path("app/sub").display()
            ),
        );
        f.home("app/.git/HEAD", "ref: refs/heads/main\n");
        for (folder, name) in [("app", "parent"), ("app/sub", "child")] {
            f.home(
                &format!("{folder}/.codex/skills/{name}/SKILL.md"),
                &format!("---\nname: {name}\ndescription: Test\n---\nBody"),
            );
        }
        let s = scan(&f.roots);
        let rows = &setup(&s).projects[0].kinds;
        let mut names: Vec<_> = rows
            .iter()
            .filter(|k| k.id == KindId::CodexSkills)
            .flat_map(|k| &k.items)
            .map(|i| i.name.as_str())
            .collect();
        names.sort();
        assert_eq!(names, ["child", "parent"], "{trust}");
    }
}

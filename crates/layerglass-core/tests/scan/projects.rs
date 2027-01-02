//! Checks projects saved by tools and what each project adds to the selected setup.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    ConfigIgnored, Detail, FileRole, Item, KindId, McpOff, Project, Source, ToolId, UseHow,
    UseState,
};
use layerglass_core::{Scan, change_matters, rules::effective_kinds, scan};

fn projects(s: &Scan, tool: ToolId) -> &[Project] {
    &s.report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .expect("tool")
        .setups[0]
        .projects
}

fn only(s: &Scan, tool: ToolId) -> &Project {
    let list = projects(s, tool);
    assert_eq!(list.len(), 1, "one project");
    &list[0]
}

fn items(p: &Project, id: KindId) -> &[Item] {
    p.kinds
        .iter()
        .find(|k| k.id == id)
        .map_or(&[], |k| k.items.as_slice())
}

fn names(p: &Project, id: KindId) -> Vec<&str> {
    items(p, id).iter().map(|i| i.name.as_str()).collect()
}

fn item<'a>(p: &'a Project, id: KindId, name: &str) -> &'a Item {
    items(p, id)
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// Creates a Claude Code setup with the supplied keys in its project record.
fn with_project(f: &Fixture, keys: &str) -> std::path::PathBuf {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true{keys} }} }} }}"#,
            dir.display()
        ),
    );
    dir
}

#[test]
fn the_home_folder_isnt_a_project_and_a_gone_one_says_so() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{}}, "/nowhere/old": {{ "hasTrustDialogAccepted": false }} }} }}"#,
            f.roots.home.display()
        ),
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(p.name, "old");
    assert_eq!(p.path, "/nowhere/old");
    assert!(p.gone);
    assert_eq!(p.trust, Some(false));
    assert!(p.kinds.is_empty());
}

#[test]
fn instructions_go_in_read_order_with_their_sources() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home("work/CLAUDE.md", "# Above\n");
    f.home("work/app/CLAUDE.md", "# App\n\n@docs/shared.md\n");
    f.home("work/app/docs/shared.md", "# Shared\n");
    f.home("work/app/CLAUDE.local.md", "# Mine\n");
    f.home("work/app/AGENTS.md", "# Not read: there is a CLAUDE.md\n");
    f.home(
        "work/app/.claude/rules/api.md",
        "---\npaths: [\"src/api/**\"]\n---\n# API\n",
    );
    let slug = f
        .path("work/app")
        .display()
        .to_string()
        .replace(['/', '.', '_'], "-");
    f.home(
        &format!(".claude/projects/{slug}/memory/MEMORY.md"),
        "- note\n",
    );
    f.home(
        &format!(".claude/projects/{slug}/memory/topic.md"),
        "# Topic\n",
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(p.trust, Some(true));
    assert_eq!(
        names(p, KindId::ClaudeMd),
        [
            "CLAUDE.md",
            "CLAUDE.md",
            "shared.md",
            "CLAUDE.local.md",
            "AGENTS.md",
            "api.md",
            "MEMORY.md",
            "topic.md"
        ]
    );
    let sources: Vec<Source> = items(p, KindId::ClaudeMd)
        .iter()
        .map(|i| i.source)
        .collect();
    assert_eq!(sources[0], Source::Project);
    assert_eq!(sources[3], Source::Local);
    assert_eq!(sources[6], Source::AutoMemory);
    let Detail::Memory(rule) = &item(p, KindId::ClaudeMd, "api.md").detail else {
        panic!("a rule");
    };
    assert_eq!(rule.paths, ["src/api/**"]);
}

#[test]
fn agents_md_loads_only_when_nothing_counts_as_a_claude_md() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home("work/app/AGENTS.md", "# Agents\n");
    let s = scan(&f.roots);
    assert_eq!(
        names(only(&s, ToolId::ClaudeCode), KindId::ClaudeMd),
        ["AGENTS.md"]
    );
    // The personal CLAUDE.md isn't an additional project source. The local instruction file in the
    // project is.
    f.home(".claude/CLAUDE.md", "# Me\n");
    let s = scan(&f.roots);
    assert_eq!(
        names(only(&s, ToolId::ClaudeCode), KindId::ClaudeMd),
        ["AGENTS.md"]
    );
    f.home("work/app/CLAUDE.local.md", "# Mine\n");
    let s = scan(&f.roots);
    assert_eq!(
        names(only(&s, ToolId::ClaudeCode), KindId::ClaudeMd),
        ["CLAUDE.local.md", "AGENTS.md"]
    );
    let Detail::Memory(agents) =
        &item(only(&s, ToolId::ClaudeCode), KindId::ClaudeMd, "AGENTS.md").detail
    else {
        panic!("memory");
    };
    assert_eq!(
        agents.off,
        Some(layerglass_core::model::MemoryOff::InstructionMode)
    );
}

#[test]
fn settings_files_are_cards_and_their_hooks_read_paths_from_the_project() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "model": "opus", "hooks": { "PostToolUse": [ { "hooks": [
          { "type": "command", "command": "\"$CLAUDE_PROJECT_DIR\"/.claude/hooks/check.sh" },
          { "type": "command", "command": "./tools/lint.sh && true" }
        ] } ] } }"#,
    );
    f.home("work/app/.claude/hooks/check.sh", "#!/bin/sh\n");
    f.home("work/app/tools/lint.sh", "#!/bin/sh\n");
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "model": "sonnet" }"#,
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let settings = p
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .expect("settings");
    assert_eq!(settings.files.len(), 2);
    let sources: Vec<(&str, Source)> = settings
        .items
        .iter()
        .map(|i| (i.name.as_str(), i.source))
        .collect();
    assert!(sources.contains(&("model", Source::Project)));
    assert!(sources.contains(&("model", Source::Local)));
    let meta = s
        .report()
        .files
        .iter()
        .find(|m| m.name == "settings.local.json")
        .expect("meta");
    assert_eq!(meta.role, Some(FileRole::LocalSettings));
    for (hook, name) in items(p, KindId::Hooks).iter().zip(["check.sh", "lint.sh"]) {
        let Detail::Hook(h) = &hook.detail else {
            panic!("a hook");
        };
        assert_eq!(h.uses[0].state, UseState::Found, "{name}");
        assert!(h.uses[0].text.ends_with(name), "{}", h.uses[0].text);
    }
    // Mark each key's location in the full project settings file just as in personal settings.
    let view = s.read_file(&meta.id).expect("view");
    assert!(
        view.marks
            .iter()
            .any(|m| m.key.as_deref() == Some("model") && m.item.is_some())
    );
}

#[test]
fn a_projects_servers_say_whether_they_are_approved() {
    let f = Fixture::new();
    with_project(
        &f,
        r#", "enabledMcpjsonServers": ["ok"], "mcpServers": { "local-one": { "command": "x" } }"#,
    );
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "ok": { "command": "a" }, "waiting": { "command": "b" }, "no": { "type": "http", "url": "https://x" } } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "disabledMcpjsonServers": ["no"] }"#,
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let off = |name: &str| {
        let Detail::McpServer(m) = &item(p, KindId::Mcp, name).detail else {
            panic!("a server");
        };
        m.off
    };
    assert_eq!(off("ok"), None);
    assert_eq!(off("waiting"), Some(McpOff::NotApproved));
    assert_eq!(off("no"), Some(McpOff::Rejected));
    let local = item(p, KindId::Mcp, "local-one");
    assert_eq!(local.source, Source::Local);
    assert_eq!(off("local-one"), None);
    assert!(local.lines.is_some());
}

#[test]
fn a_projects_own_skills_agents_styles_and_workflows_are_its_own() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        "work/app/.claude/skills/shoot/SKILL.md",
        "---\nname: shoot\n---\n",
    );
    f.home(
        "work/app/.claude/commands/fix.md",
        "---\ndescription: Fix\n---\n",
    );
    f.home(
        "work/app/.claude/agents/rev.md",
        "---\nname: rev\ndescription: Reviews\n---\n",
    );
    f.home(
        "work/app/.claude/output-styles/terse.md",
        "---\nname: Terse\n---\n",
    );
    f.home(
        "work/app/.claude/workflows/ship.js",
        "export const meta = { name: 'ship' };\n",
    );
    f.home(".claude/skills/mine/SKILL.md", "---\nname: mine\n---\n");
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let mut skills = names(p, KindId::Skills);
    skills.sort_unstable();
    assert_eq!(skills, ["fix", "shoot"]);
    assert_eq!(item(p, KindId::Skills, "shoot").source, Source::Project);
    assert_eq!(names(p, KindId::Subagents), ["rev"]);
    assert_eq!(names(p, KindId::OutputStyles), ["Terse"]);
    assert_eq!(items(p, KindId::Workflows)[0].source, Source::Project);
    // Register the project's own files separately from files in the setup that apply to all
    // projects.
    assert!(p.files.len() >= 5);
    let names_in_setup = &s.report().tools[0].setups[0].files;
    let project_skill = p
        .files
        .iter()
        .find(|x| x.kinds == [KindId::Skills])
        .expect("a skill file");
    assert!(!names_in_setup.iter().any(|x| x.file == project_skill.file));
}

/// Returns the memory directory paths recorded for a subagent and whether each exists.
fn memory_of(item: &Item) -> Vec<(&str, UseState)> {
    let Detail::Subagent(agent) = &item.detail else {
        panic!("not a subagent");
    };
    agent
        .uses
        .iter()
        .filter(|u| u.how == UseHow::Memory)
        .map(|u| (u.text.as_str(), u.state))
        .collect()
}

#[test]
fn a_project_subagents_user_memory_is_in_the_setups_folder_not_the_projects() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        "work/app/.claude/agents/rev.md",
        "---\nname: rev\ndescription: Reviews\nmemory: user\n---\n",
    );
    f.home(".claude/agent-memory/rev/MEMORY.md", "# Notes\n");
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(
        memory_of(item(p, KindId::Subagents, "rev")),
        [("~/.claude/agent-memory/rev/MEMORY.md", UseState::Found)]
    );
}

#[test]
fn a_project_subagents_project_and_local_memory_are_in_the_project() {
    let f = Fixture::new();
    let dir = with_project(&f, "");
    f.home(
        "work/app/.claude/agents/shared.md",
        "---\nname: shared\ndescription: S\nmemory: project\n---\n",
    );
    f.home(
        "work/app/.claude/agents/mine.md",
        "---\nname: mine\ndescription: M\nmemory: local\n---\n",
    );
    f.home(
        "work/app/.claude/agent-memory/shared/MEMORY.md",
        "# Notes\n",
    );
    f.home(
        ".claude/agents/everywhere.md",
        "---\nname: everywhere\ndescription: E\nmemory: project\n---\n",
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(
        memory_of(item(p, KindId::Subagents, "shared")),
        [(
            "~/work/app/.claude/agent-memory/shared/MEMORY.md",
            UseState::Found
        )]
    );
    assert_eq!(
        memory_of(item(p, KindId::Subagents, "mine")),
        [(
            "~/work/app/.claude/agent-memory-local/mine/MEMORY.md",
            UseState::Missing
        )]
    );
    // The tool page has no selected project, so the location of project memory depends on which
    // project opens next.
    let setup = &s.report().tools[0].setups[0];
    let everywhere = setup
        .kinds
        .iter()
        .find(|k| k.id == KindId::Subagents)
        .and_then(|k| k.items.iter().find(|i| i.name == "everywhere"))
        .expect("the user's subagent");
    assert!(memory_of(everywhere).is_empty());
    // Detect newly created project memory. Watch the memory tree and include the local memory
    // directory in the project when it appears.
    let watched = s.watch_paths();
    let new_note = dir.join(".claude/agent-memory/shared/topic.md");
    assert!(
        watched
            .iter()
            .any(|w| w.tree && new_note.starts_with(&w.path))
    );
    assert!(change_matters(
        &watched,
        &dir.join(".claude/agent-memory-local")
    ));
}

#[test]
fn a_project_can_switch_a_plugin_and_one_on_only_here_brings_its_things_here() {
    let f = Fixture::new();
    let dir = with_project(&f, "");
    let cache = f.path(".claude/plugins/cache/m");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{
              "everywhere@m": [ {{ "scope": "user", "installPath": "{0}/everywhere/1.0.0", "version": "1.0.0" }} ],
              "here@m": [ {{ "scope": "project", "projectPath": "{1}", "installPath": "{0}/here/1.0.0", "version": "1.0.0" }} ]
            }} }}"#,
            cache.display(),
            dir.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/everywhere/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "everywhere" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/here/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "here" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/here/1.0.0/skills/brought/SKILL.md",
        "---\nname: brought\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "everywhere@m": true } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enabledPlugins": { "everywhere@m": false, "here@m": true } }"#,
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let on: Vec<(bool, usize)> = p
        .plugin_switches
        .iter()
        .map(|x| (x.on, x.uses.len()))
        .collect();
    assert_eq!(on, [(false, 1), (true, 1)]);
    assert_eq!(names(p, KindId::Plugins), ["here"]);
    assert_eq!(item(p, KindId::Plugins, "here").source, Source::Project);
    let brought = item(p, KindId::Skills, "brought");
    assert_eq!(brought.source, Source::Plugin);
    assert_eq!(
        brought.plugin.as_deref(),
        Some(item(p, KindId::Plugins, "here").id.as_str())
    );
    // Keep project-specific memory out of the setup that applies to all projects.
    let setup = &s.report().tools[0].setups[0];
    let skills = setup
        .kinds
        .iter()
        .find(|k| k.id == KindId::Skills)
        .expect("skills");
    assert!(skills.items.is_empty());
}

/// Creates a temporary project where tool@m depends on lib@m. Both lib@m and other@m are off by
/// default, and personal settings disable tool@m. Project settings use the supplied switches.
fn tool_needing_lib(f: &Fixture, switches: &str) {
    with_project(f, "");
    let cache = f.path(".claude/plugins/cache/m");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{
              "tool@m": [ {{ "scope": "user", "installPath": "{0}/tool/1.0.0", "version": "1.0.0" }} ],
              "lib@m": [ {{ "scope": "user", "installPath": "{0}/lib/1.0.0", "version": "1.0.0" }} ],
              "other@m": [ {{ "scope": "user", "installPath": "{0}/other/1.0.0", "version": "1.0.0" }} ]
            }} }}"#,
            cache.display()
        ),
    );
    let manifest = |name: &str, text: &str| {
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/.claude-plugin/plugin.json"),
            text,
        );
    };
    manifest("tool", r#"{ "name": "tool", "dependencies": ["lib"] }"#);
    manifest("lib", r#"{ "name": "lib", "defaultEnabled": false }"#);
    manifest("other", r#"{ "name": "other", "defaultEnabled": false }"#);
    f.home(
        ".claude/plugins/cache/m/lib/1.0.0/skills/shared/SKILL.md",
        "---\nname: shared\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "tool@m": false } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        &format!(r#"{{ "enabledPlugins": {{ {switches} }} }}"#),
    );
}

#[test]
fn a_plugin_on_only_in_a_project_brings_the_plugins_it_depends_on_with_it() {
    let f = Fixture::new();
    // Personal settings disable the plugin. Only this project enables it.
    tool_needing_lib(&f, r#""tool@m": true"#);
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let mut plugins = names(p, KindId::Plugins);
    plugins.sort_unstable();
    assert_eq!(plugins, ["lib", "tool"]);
    assert_eq!(item(p, KindId::Skills, "shared").source, Source::Plugin);
}

#[test]
fn a_dependency_the_project_turns_off_stays_off() {
    let f = Fixture::new();
    tool_needing_lib(&f, r#""tool@m": true, "lib@m": false"#);
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(names(p, KindId::Plugins), ["tool"]);
}

#[test]
fn a_dependency_the_project_turns_on_itself_shows_once() {
    let f = Fixture::new();
    tool_needing_lib(&f, r#""tool@m": true, "lib@m": true"#);
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    let mut plugins = names(p, KindId::Plugins);
    plugins.sort_unstable();
    assert_eq!(plugins, ["lib", "tool"]);
}

#[test]
fn a_projects_settings_can_set_cross_session_messaging() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "crossSessionInbound": "hold" }"#,
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::ClaudeCode);
    assert_eq!(names(p, KindId::Messaging), ["crossSessionInbound"]);
    assert_eq!(
        item(p, KindId::Messaging, "crossSessionInbound").source,
        Source::Local
    );
}

fn codex_project(f: &Fixture, trust: &str) -> std::path::PathBuf {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "model = \"gpt\"\n\n[projects.\"{}\"]\ntrust_level = \"{trust}\"\n",
            dir.display()
        ),
    );
    dir
}

const CODEX_CONFIG: &str = r#"model = "small"
notify = ["say", "done"]

[mcp_servers.docs]
command = "docs"

[[hooks.Stop]]
[[hooks.Stop.hooks]]
type = "command"
command = "./check.sh"
"#;

#[test]
fn codex_project_config_says_what_it_cannot_set() {
    let f = Fixture::new();
    codex_project(&f, "trusted");
    f.home("work/app/.codex/config.toml", CODEX_CONFIG);
    f.home("work/app/check.sh", "#!/bin/sh\n");
    f.home("work/app/AGENTS.md", "# App\n");
    f.home(
        "work/app/.agents/skills/shot/SKILL.md",
        "---\nname: shot\n---\n",
    );
    f.home(
        "work/app/.codex/rules/r.rules",
        "prefix_rule(pattern = [\"a\"])\n",
    );
    f.home(
        "work/app/.codex/agents/a.toml",
        "name = \"a\"\ndescription = \"d\"\ndeveloper_instructions = \"x\"\n",
    );
    let s = scan(&f.roots);
    let p = only(&s, ToolId::Codex);
    assert_eq!(p.trust, Some(true));
    assert_eq!(names(p, KindId::CodexInstructions), ["AGENTS.md"]);
    assert_eq!(item(p, KindId::CodexSkills, "shot").source, Source::Project);
    assert_eq!(names(p, KindId::CodexMcp), ["docs"]);
    assert_eq!(names(p, KindId::CodexRules), ["r.rules"]);
    assert_eq!(names(p, KindId::CodexSubagents), ["a"]);
    let Detail::Hook(hook) = &items(p, KindId::CodexHooks)[0].detail else {
        panic!("a hook");
    };
    assert_eq!(hook.uses[0].state, UseState::Found);
    let ignored = |name: &str| {
        let Detail::ConfigKey(k) = &item(p, KindId::CodexConfig, name).detail else {
            panic!("a key");
        };
        k.ignored
    };
    assert_eq!(ignored("model"), None);
    assert_eq!(ignored("notify"), Some(ConfigIgnored::NotInProject));
}

#[test]
fn an_untrusted_codex_project_keeps_project_instructions_and_config_inactive() {
    let f = Fixture::new();
    codex_project(&f, "untrusted");
    f.home("work/app/.codex/config.toml", CODEX_CONFIG);
    f.home(
        "work/app/.codex/rules/r.rules",
        "prefix_rule(pattern = [\"a\"])\n",
    );
    f.home("work/app/AGENTS.md", "# App\n");
    let s = scan(&f.roots);
    let p = only(&s, ToolId::Codex);
    assert_eq!(p.trust, Some(false));
    assert_eq!(names(p, KindId::CodexInstructions), ["AGENTS.md"]);
    assert!(
        matches!(&item(p, KindId::CodexInstructions, "AGENTS.md").detail,
        Detail::Memory(memory) if memory.off == Some(layerglass_core::model::MemoryOff::Untrusted))
    );
    assert!(names(p, KindId::CodexMcp).is_empty());
    assert!(names(p, KindId::CodexHooks).is_empty());
    assert!(names(p, KindId::CodexRules).is_empty());
    let Detail::ConfigKey(k) = &item(p, KindId::CodexConfig, "model").detail else {
        panic!("a key");
    };
    assert_eq!(k.ignored, Some(ConfigIgnored::Untrusted));
    let config = s
        .report()
        .files
        .iter()
        .find(|m| m.path.ends_with("app/.codex/config.toml"))
        .expect("meta");
    let listed = p
        .files
        .iter()
        .find(|x| x.file == config.id)
        .expect("listed");
    assert!(listed.idle);
}

#[test]
fn the_same_folder_has_the_same_id_in_both_tools_and_changes_in_it_are_watched() {
    let f = Fixture::new();
    with_project(&f, "");
    codex_project(&f, "trusted");
    f.home("work/app/.claude/settings.json", "{}\n");
    f.home("work/app/.claude/skills/a/SKILL.md", "---\nname: a\n---\n");
    f.home("work/app/.claude/worktrees/x/big.txt", "x\n");
    let s = scan(&f.roots);
    assert_eq!(only(&s, ToolId::ClaudeCode).id, only(&s, ToolId::Codex).id);
    let watched = s.watch_paths();
    let matters = |rel: &str| change_matters(&watched, &f.path(rel));
    assert!(matters("work/app/.claude/settings.json"));
    assert!(matters("work/app/.claude/skills/b/SKILL.md"));
    // The watcher should detect the creation of a known configuration file in the project directory
    // or its .claude subdirectory even if the file was missing when watching began.
    assert!(matters("work/app/.mcp.json"));
    assert!(matters("work/app/CLAUDE.md"));
    assert!(matters("work/app/.claude/settings.local.json"));
    assert!(matters("work/app/.claude/skills"));
    assert!(matters("work/app/.codex"));
    // Unrelated files don't count as configuration changes. Watch only the designated direct
    // children of these two directories.
    assert!(!matters("work/app/README.md"));
    assert!(!matters("work/app/.claude/scheduled_tasks.lock"));
    assert!(
        !watched
            .iter()
            .any(|w| w.tree && f.path("work/app/src/main.rs").starts_with(&w.path))
    );
    assert!(
        !watched
            .iter()
            .any(|w| w.tree && f.path("work/app/.claude/worktrees/x").starts_with(&w.path))
    );
}

/// Returns built-in skills whose behavior in the Codex project differs from personal settings,
/// along with their loading status in that project.
fn restated_skills(p: &Project) -> Vec<(&str, Option<&str>)> {
    p.restated
        .iter()
        .filter_map(|i| match &i.detail {
            Detail::Skill(skill) => Some((i.name.as_str(), skill.visibility.as_deref())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_trusted_codex_project_can_turn_the_bundled_skills_off_or_back_on() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/skills/.system/skill-creator/SKILL.md",
        "---\nname: skill-creator\n---\n",
    );
    let config = |user_bundled: &str, trust: &str| {
        f.home(
            ".codex/config.toml",
            &format!(
                "{user_bundled}[projects.\"{}\"]\ntrust_level = \"{trust}\"\n",
                dir.display()
            ),
        );
    };
    f.home(
        "work/app/.codex/config.toml",
        "[skills.bundled]\nenabled = false\n",
    );
    config("", "trusted");
    let s = scan(&f.roots);
    assert_eq!(
        restated_skills(only(&s, ToolId::Codex)),
        [("skill-creator", Some("off"))]
    );
    // Configuration under .codex/ in an untrusted project has no effect.
    config("", "untrusted");
    let s = scan(&f.roots);
    assert!(restated_skills(only(&s, ToolId::Codex)).is_empty());
    // Disable it in personal settings and reenable it in project settings.
    f.home(
        "work/app/.codex/config.toml",
        "[skills.bundled]\nenabled = true\n",
    );
    config("[skills.bundled]\nenabled = false\n\n", "trusted");
    let s = scan(&f.roots);
    assert_eq!(
        restated_skills(only(&s, ToolId::Codex)),
        [("skill-creator", None)]
    );
}

/// Trusts a project and prepares personal configuration with an MCP server, a personal skill, a
/// built-in skill, and a plugin with its own skill.
fn codex_with_a_plugin(f: &Fixture) {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    for path in [
        ".agents/skills/mine/SKILL.md",
        ".codex/skills/.system/skill-creator/SKILL.md",
        ".codex/plugins/cache/market/notes/1.0.0/skills/jot/SKILL.md",
    ] {
        f.home(path, "---\ndescription: Demo.\n---\n");
    }
    f.home(
        ".codex/plugins/cache/market/notes/1.0.0/.codex-plugin/plugin.json",
        r#"{"name":"notes"}"#,
    );
    f.home(
        ".codex/config.toml",
        &format!(
            "[plugins.\"notes@market\"]\nenabled = true\n[mcp_servers.demo]\ncommand = \"demo\"\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
}

#[test]
fn a_plugin_folder_names_the_personal_items_in_a_codex_project_too() {
    let f = Fixture::new();
    codex_with_a_plugin(&f);
    f.home(
        "work/app/.codex/config.toml",
        "[skills.bundled]\nenabled = false\n",
    );
    let s = scan(&f.roots);
    let setup = &s
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .expect("codex")
        .setups[0];
    let kinds = effective_kinds(setup, &setup.projects[0]);
    let plugin = kinds
        .iter()
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::Plugin(plugin) => Some(plugin),
            _ => None,
        })
        .expect("plugin");
    let folder = plugin.folder.as_ref().expect("folder");
    let skill = folder.entries.iter().find(|e| e.name == "SKILL.md");
    assert!(skill.expect("skill").item.is_some());
}

#[test]
fn a_codex_project_lists_only_the_personal_items_its_own_config_changes() {
    let f = Fixture::new();
    codex_with_a_plugin(&f);
    let names = |s: &Scan| {
        only(s, ToolId::Codex)
            .restated
            .iter()
            .map(|i| i.name.clone())
            .collect::<Vec<_>>()
    };
    assert!(names(&scan(&f.roots)).is_empty());
    f.home(
        "work/app/.codex/config.toml",
        "[skills.bundled]\nenabled = false\n",
    );
    let s = scan(&f.roots);
    assert_eq!(names(&s), ["skill-creator"]);
    // The file list also includes only the project's own files and those read differently.
    let files: Vec<_> = only(&s, ToolId::Codex)
        .files
        .iter()
        .filter_map(|here| s.report().files.iter().find(|f| f.id == here.file))
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(files, ["~/work/app/.codex/config.toml"]);
}

#[test]
fn a_skill_the_user_turns_off_by_name_is_off_in_a_codex_project_too() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "[[skills.config]]\nname = \"foo\"\nenabled = false\n\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    f.home(
        "work/app/.agents/skills/foo/SKILL.md",
        "---\nname: foo\n---\n",
    );
    let s = scan(&f.roots);
    let Detail::Skill(skill) = &item(only(&s, ToolId::Codex), KindId::CodexSkills, "foo").detail
    else {
        panic!("a skill");
    };
    assert_eq!(skill.visibility.as_deref(), Some("off"));
}

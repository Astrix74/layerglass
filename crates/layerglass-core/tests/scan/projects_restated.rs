//! Checks how project settings, declarations with matching names, and project installations change
//! what loads in that project while preserving the personal page and other projects' states.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    Detail, Group, HookOff, Item, Kind, KindId, McpOff, Project, Setup, Skill, Source, ToolId,
};
use layerglass_core::{Scan, scan};

fn setup(s: &Scan, tool: ToolId) -> &Setup {
    &s.report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .expect("tool")
        .setups[0]
}

fn project(s: &Scan, tool: ToolId) -> &Project {
    let list = &setup(s, tool).projects;
    assert_eq!(list.len(), 1, "one project");
    &list[0]
}

fn kind(kinds: &[Kind], id: KindId) -> &[Item] {
    kinds
        .iter()
        .find(|k| k.id == id)
        .map_or(&[], |k| k.items.as_slice())
}

fn named<'a>(items: &'a [Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn restated<'a>(p: &'a Project, name: &str) -> Option<&'a Item> {
    p.restated.iter().find(|i| i.name == name)
}

fn hook_off(item: &Item) -> Option<HookOff> {
    match &item.detail {
        Detail::Hook(hook) => hook.off,
        _ => panic!("not a hook"),
    }
}

fn server_off(item: &Item) -> Option<McpOff> {
    match &item.detail {
        Detail::McpServer(server) => server.off,
        _ => panic!("not a server"),
    }
}

fn skill(item: &Item) -> &Skill {
    match &item.detail {
        Detail::Skill(skill) => skill,
        _ => panic!("not a skill"),
    }
}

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

const MANAGED: &str = "Library/Application Support/ClaudeCode";

fn hooks_in(command: &str) -> String {
    format!(
        r#""hooks": {{ "Stop": [ {{ "hooks": [ {{ "type": "command", "command": "{command}" }} ] }} ] }}"#
    )
}

#[test]
fn a_projects_disable_all_hooks_turns_off_its_hooks_and_the_personal_ones() {
    let f = Fixture::new();
    with_project(&f, "");
    f.system(
        &format!("{MANAGED}/managed-settings.json"),
        &format!("{{ {} }}", hooks_in("admin")),
    );
    f.home(
        ".claude/settings.json",
        &format!("{{ {} }}", hooks_in("mine")),
    );
    f.home(
        "work/app/.claude/settings.json",
        &format!(r#"{{ "disableAllHooks": true, {} }}"#, hooks_in("ours")),
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    assert_eq!(
        hook_off(named(kind(&p.kinds, KindId::Hooks), "ours")),
        Some(HookOff::DisableAllHooks)
    );
    assert_eq!(
        hook_off(restated(p, "mine").expect("restated")),
        Some(HookOff::DisableAllHooks)
    );
    // Only managed switches control hooks supplied by the administrator.
    assert!(restated(p, "admin").is_none());
    // The hook still runs under its original settings in other projects.
    let personal = named(
        kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Hooks),
        "mine",
    );
    assert_eq!(hook_off(personal), None);
}

#[test]
fn a_project_can_turn_hooks_back_on_for_itself() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        ".claude/settings.json",
        &format!(r#"{{ "disableAllHooks": true, {} }}"#, hooks_in("mine")),
    );
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "disableAllHooks": false }"#,
    );
    let s = scan(&f.roots);
    let everywhere = named(
        kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Hooks),
        "mine",
    );
    assert_eq!(hook_off(everywhere), Some(HookOff::DisableAllHooks));
    let here = restated(project(&s, ToolId::ClaudeCode), "mine").expect("restated");
    assert_eq!(hook_off(here), None);
}

#[test]
fn allow_managed_hooks_only_covers_a_projects_hooks() {
    let f = Fixture::new();
    with_project(&f, "");
    f.system(
        &format!("{MANAGED}/managed-settings.json"),
        r#"{ "allowManagedHooksOnly": true }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        &format!("{{ {} }}", hooks_in("ours")),
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    assert_eq!(
        hook_off(named(kind(&p.kinds, KindId::Hooks), "ours")),
        Some(HookOff::AllowManagedHooksOnly)
    );
}

#[test]
fn skill_overrides_in_a_projects_settings_count_for_its_skills_and_the_personal_ones() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(".claude/skills/mine/SKILL.md", "---\nname: mine\n---\n");
    f.home(
        "work/app/.claude/skills/ours/SKILL.md",
        "---\nname: ours\n---\n",
    );
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "skillOverrides": { "mine": "off", "ours": "name-only" } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let ours = skill(named(kind(&p.kinds, KindId::Skills), "ours"));
    assert_eq!(ours.visibility.as_deref(), Some("name-only"));
    assert_eq!(ours.uses.len(), 1);
    let mine = skill(restated(p, "mine").expect("restated"));
    assert_eq!(mine.visibility.as_deref(), Some("off"));
    // Other projects keep the original settings.
    let everywhere = named(
        kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Skills),
        "mine",
    );
    assert_eq!(skill(everywhere).visibility, None);
}

#[test]
fn the_local_override_beats_the_shared_one_and_the_administrators_beats_both() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(".claude/skills/a/SKILL.md", "---\nname: a\n---\n");
    f.home(".claude/skills/b/SKILL.md", "---\nname: b\n---\n");
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "skillOverrides": { "a": "name-only", "b": "name-only" } }"#,
    );
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "skillOverrides": { "a": "off", "b": "off" } }"#,
    );
    f.system(
        &format!("{MANAGED}/managed-settings.json"),
        r#"{ "skillOverrides": { "b": "on" } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    // Identify the settings file that determines skill visibility.
    let decided_by = |skill: &Skill| {
        let id = skill.uses.first()?.file.as_deref()?;
        s.report().files.iter().find(|file| file.id == id)?.role
    };
    let a = skill(restated(p, "a").expect("a"));
    assert_eq!(a.visibility.as_deref(), Some("off"));
    assert_eq!(
        decided_by(a),
        Some(layerglass_core::model::FileRole::LocalSettings)
    );
    let b = skill(restated(p, "b").expect("b"));
    assert_eq!(b.visibility.as_deref(), Some("on"));
    assert_eq!(
        decided_by(b),
        Some(layerglass_core::model::FileRole::ManagedSettings)
    );
}

#[test]
fn names_clash_as_the_docs_say_inside_a_project_and_with_the_setup() {
    let f = Fixture::new();
    with_project(&f, "");
    // A skill takes precedence over a legacy command with the same name.
    f.home(
        "work/app/.claude/skills/both/SKILL.md",
        "---\nname: both\n---\n",
    );
    f.home("work/app/.claude/commands/both.md", "Do it.\n");
    // Personal declarations take precedence over project declarations. Managed declarations take
    // precedence over both.
    f.home(".claude/skills/shared/SKILL.md", "---\nname: shared\n---\n");
    f.home(
        "work/app/.claude/skills/shared/SKILL.md",
        "---\nname: shared\n---\n",
    );
    f.system(
        &format!("{MANAGED}/.claude/skills/admin/SKILL.md"),
        "---\nname: admin\n---\n",
    );
    f.home(".claude/skills/admin/SKILL.md", "---\nname: admin\n---\n");
    f.home(
        "work/app/.claude/skills/admin/SKILL.md",
        "---\nname: admin\n---\n",
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let own = kind(&p.kinds, KindId::Skills);
    let the_skill = own
        .iter()
        .find(|i| i.name == "both" && i.group == Group::Plain)
        .expect("skill");
    assert_eq!(skill(the_skill).replaced_by, None);
    let the_command = own
        .iter()
        .find(|i| i.name == "both" && i.id != the_skill.id)
        .expect("command");
    assert_eq!(
        skill(the_command).replaced_by.as_deref(),
        Some(the_skill.id.as_str())
    );
    let setups = kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Skills);
    let personal = setups
        .iter()
        .find(|i| i.name == "shared" && i.source == Source::User)
        .expect("personal");
    assert_eq!(
        skill(named(own, "shared")).replaced_by.as_deref(),
        Some(personal.id.as_str())
    );
    let admins = setups
        .iter()
        .find(|i| i.name == "admin" && i.source == Source::Managed)
        .expect("administrator's");
    assert_eq!(
        skill(named(own, "admin")).replaced_by.as_deref(),
        Some(admins.id.as_str())
    );
}

#[test]
fn a_projects_output_style_setting_picks_among_the_personal_ones_too() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(".claude/output-styles/a.md", "---\nname: a\n---\n");
    f.home(".claude/output-styles/b.md", "---\nname: b\n---\n");
    f.home(".claude/settings.json", r#"{ "outputStyle": "a" }"#);
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "outputStyle": "b" }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let in_use = |item: &Item| match &item.detail {
        Detail::OutputStyle(style) => style.in_use,
        _ => panic!("not a style"),
    };
    assert!(!in_use(restated(p, "a").expect("a")));
    assert!(in_use(restated(p, "b").expect("b")));
}

#[test]
fn a_picked_style_name_written_in_two_places_marks_only_one_in_use() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(".claude/output-styles/x.md", "---\nname: x\n---\n");
    f.home("work/app/.claude/output-styles/x.md", "---\nname: x\n---\n");
    f.home(".claude/settings.json", r#"{ "outputStyle": "x" }"#);
    let s = scan(&f.roots);
    let in_use = |item: &Item| match &item.detail {
        Detail::OutputStyle(style) => style.in_use,
        _ => panic!("not a style"),
    };
    let p = project(&s, ToolId::ClaudeCode);
    let own = named(kind(&p.kinds, KindId::OutputStyles), "x");
    assert!(!in_use(own), "the personal one comes first");
    let personal = named(
        kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::OutputStyles),
        "x",
    );
    assert!(in_use(personal));
    assert!(restated(p, "x").is_none());
}

fn with_servers(f: &Fixture, keys: &str) {
    with_project(
        f,
        &format!(r#", "mcpServers": {{ "local-one": {{ "command": "l" }} }}{keys}"#),
    );
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "shared-one": { "command": "s" }, "provided": { "command": "p" } } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enableAllProjectMcpServers": true }"#,
    );
}

#[test]
fn managed_mcp_json_leaves_a_project_only_the_administrators_servers() {
    let f = Fixture::new();
    with_servers(&f, "");
    f.system(
        &format!("{MANAGED}/managed-mcp.json"),
        r#"{ "mcpServers": { "admin": { "command": "a" } } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let own = kind(&p.kinds, KindId::Mcp);
    for name in ["local-one", "shared-one"] {
        assert_eq!(
            server_off(named(own, name)),
            Some(McpOff::ManagedOnly),
            "{name}"
        );
    }
}

#[test]
fn a_server_the_administrator_provides_replaces_a_projects_of_that_name() {
    let f = Fixture::new();
    with_servers(&f, "");
    f.system(
        &format!("{MANAGED}/managed-settings.json"),
        r#"{ "managedMcpServers": { "provided": { "type": "http", "url": "https://a.example" } } }"#,
    );
    let s = scan(&f.roots);
    let own_servers = project(&s, ToolId::ClaudeCode);
    let own = kind(&own_servers.kinds, KindId::Mcp);
    assert_eq!(server_off(named(own, "provided")), Some(McpOff::Replaced));
    assert_eq!(server_off(named(own, "shared-one")), None);
}

#[test]
fn an_approved_project_server_with_a_url_but_no_type_still_doesnt_connect() {
    let f = Fixture::new();
    with_servers(&f, "");
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "typeless": { "url": "https://mcp.example/x" } } }"#,
    );
    let s = scan(&f.roots);
    let own = kind(&project(&s, ToolId::ClaudeCode).kinds, KindId::Mcp);
    assert_eq!(
        server_off(named(own, "typeless")),
        Some(McpOff::UrlWithoutType)
    );
}

#[test]
fn a_server_turned_off_for_this_project_says_so_here_and_only_here() {
    let f = Fixture::new();
    with_servers(&f, r#", "disabledMcpServers": ["mine", "local-one"]"#);
    let global = f.path(".claude.json");
    let text = std::fs::read_to_string(&global).expect("global");
    let text = text.replacen(
        "{ \"projects\"",
        r#"{ "mcpServers": { "mine": { "command": "m" } }, "projects""#,
        1,
    );
    std::fs::write(&global, text).expect("write");
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    assert_eq!(
        server_off(restated(p, "mine").expect("restated")),
        Some(McpOff::DisabledHere)
    );
    assert_eq!(
        server_off(named(kind(&p.kinds, KindId::Mcp), "local-one")),
        Some(McpOff::DisabledHere)
    );
    let everywhere = named(
        kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Mcp),
        "mine",
    );
    assert_eq!(server_off(everywhere), None);
}

#[test]
fn a_closer_server_of_a_name_wins_and_one_that_isnt_loaded_takes_nothing() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "mcpServers": {{ "one": {{ "command": "u" }}, "two": {{ "command": "u2" }} }},
              "projects": {{ "{}": {{ "hasTrustDialogAccepted": true, "mcpServers": {{ "one": {{ "command": "l" }} }} }} }} }}"#,
            dir.display()
        ),
    );
    // This project hasn't approved `two`, so the personal server stays in effect.
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "one": { "command": "s" }, "two": { "command": "s2" } } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let own = kind(&p.kinds, KindId::Mcp);
    let of = |source: Source, name: &str| {
        own.iter()
            .find(|i| i.source == source && i.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert_eq!(server_off(of(Source::Local, "one")), None);
    assert_eq!(
        server_off(of(Source::Project, "one")),
        Some(McpOff::NotApproved)
    );
    assert_eq!(
        server_off(of(Source::Project, "two")),
        Some(McpOff::NotApproved)
    );
    assert_eq!(
        server_off(restated(p, "one").expect("restated")),
        Some(McpOff::Overridden)
    );
    assert!(restated(p, "two").is_none());
}

#[test]
fn a_plugins_server_matches_by_what_it_connects_to_not_its_name() {
    let f = Fixture::new();
    let cache = f.path(".claude/plugins/cache/m/p/1.0.0");
    f.home(
        ".claude.json",
        r#"{ "mcpServers": {
          "named-differently": { "type": "http", "url": "https://API.example.com:443/mcp/" },
          "same-name": { "type": "http", "url": "https://other.example.com" }
        } }"#,
    );
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "p@m": [ {{ "scope": "user", "installPath": "{}", "version": "1.0.0" }} ] }} }}"#,
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.mcp.json",
        r#"{ "mcpServers": {
          "duplicate": { "type": "http", "url": "https://api.example.com/mcp" },
          "same-name": { "type": "http", "url": "https://plugin.example.com" }
        } }"#,
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    let s = scan(&f.roots);
    let servers = kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Mcp);
    let of_plugin = |name: &str| {
        servers
            .iter()
            .find(|i| i.source == Source::Plugin && i.name == name)
            .expect("plugin's")
    };
    assert_eq!(server_off(of_plugin("duplicate")), Some(McpOff::Overridden));
    assert_eq!(server_off(of_plugin("same-name")), None);
}

#[test]
fn two_addresses_that_differ_only_in_a_masked_part_arent_the_same_server() {
    let f = Fixture::new();
    let cache = f.path(".claude/plugins/cache/m/p/1.0.0");
    f.home(
        ".claude.json",
        r#"{ "mcpServers": {
          "mine": { "type": "http", "url": "https://mcp.example.com/ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" }
        } }"#,
    );
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "p@m": [ {{ "scope": "user", "installPath": "{}", "version": "1.0.0" }} ] }} }}"#,
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.mcp.json",
        r#"{ "mcpServers": {
          "theirs": { "type": "http", "url": "https://mcp.example.com/ghp_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB" }
        } }"#,
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    let s = scan(&f.roots);
    let servers = kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Mcp);
    assert_eq!(server_off(named(servers, "theirs")), None);
}

#[test]
fn a_plugins_server_isnt_a_duplicate_of_one_that_lost_its_name() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    let cache = f.path(".claude/plugins/cache/m");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "mcpServers": {{ "a": {{ "type": "http", "url": "https://x.example.com" }} }},
              "projects": {{ "{}": {{ "hasTrustDialogAccepted": true,
                "mcpServers": {{ "a": {{ "type": "http", "url": "https://y.example.com" }} }} }} }} }}"#,
            dir.display()
        ),
    );
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{
              "p@m": [ {{ "scope": "user", "installPath": "{0}/p/1.0.0", "version": "1.0.0" }} ],
              "q@m": [ {{ "scope": "user", "installPath": "{0}/q/1.0.0", "version": "1.0.0" }} ]
            }} }}"#,
            cache.display()
        ),
    );
    for name in ["p", "q"] {
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/.claude-plugin/plugin.json"),
            &format!(r#"{{ "name": "{name}" }}"#),
        );
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/.mcp.json"),
            &format!(
                r#"{{ "mcpServers": {{ "from-{name}": {{ "type": "http", "url": "https://x.example.com" }} }} }}"#
            ),
        );
    }
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true, "q@m": true } }"#,
    );
    let s = scan(&f.roots);
    // The personal server uses this address for all projects, so both plugin declarations are
    // duplicate connections.
    let everywhere = kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::Mcp);
    assert_eq!(
        server_off(named(everywhere, "from-p")),
        Some(McpOff::Overridden)
    );
    // This project overrides the personal server by name, so the first plugin declaration becomes
    // the effective connection for this address.
    let p = project(&s, ToolId::ClaudeCode);
    assert_eq!(
        server_off(restated(p, "a").expect("a")),
        Some(McpOff::Overridden)
    );
    assert_eq!(server_off(restated(p, "from-p").expect("from-p")), None);
    assert!(restated(p, "from-q").is_none());
    assert_eq!(
        server_off(named(everywhere, "from-q")),
        Some(McpOff::Overridden)
    );
}

#[test]
fn a_plugins_server_turned_off_here_is_written_under_its_scoped_name() {
    let f = Fixture::new();
    let cache = f.path(".claude/plugins/cache/m/p/1.0.0");
    with_project(&f, r#", "disabledMcpServers": ["plugin:p:tools"]"#);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "p@m": [ {{ "scope": "user", "installPath": "{}", "version": "1.0.0" }} ] }} }}"#,
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.mcp.json",
        r#"{ "mcpServers": { "tools": { "command": "t" } } }"#,
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    let s = scan(&f.roots);
    assert_eq!(
        server_off(restated(project(&s, ToolId::ClaudeCode), "tools").expect("restated")),
        Some(McpOff::DisabledHere)
    );
}

#[test]
fn the_highest_file_that_writes_enable_all_decides() {
    let f = Fixture::new();
    with_project(&f, "");
    f.home(
        ".claude/settings.json",
        r#"{ "enableAllProjectMcpServers": true }"#,
    );
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "enableAllProjectMcpServers": false }"#,
    );
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "a": { "command": "a" } } }"#,
    );
    let s = scan(&f.roots);
    let own = kind(&project(&s, ToolId::ClaudeCode).kinds, KindId::Mcp);
    assert_eq!(server_off(named(own, "a")), Some(McpOff::NotApproved));
}

#[test]
fn a_plugin_the_administrator_turned_off_stays_off_in_a_project() {
    let f = Fixture::new();
    let dir = with_project(&f, "");
    let cache = f.path(".claude/plugins/cache/m/x/1.0.0");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "x@m": [ {{ "scope": "project", "projectPath": "{}", "installPath": "{}", "version": "1.0.0" }} ] }} }}"#,
            dir.display(),
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/x/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "x" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/x/1.0.0/skills/brought/SKILL.md",
        "---\nname: brought\n---\n",
    );
    f.system(
        &format!("{MANAGED}/managed-settings.json"),
        r#"{ "enabledPlugins": { "x@m": false } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enabledPlugins": { "x@m": true } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    assert!(p.plugin_switches.is_empty());
    assert!(kind(&p.kinds, KindId::Skills).is_empty());
}

#[test]
fn a_style_that_forces_itself_beats_the_picked_one_and_the_first_loaded_counts() {
    let f = Fixture::new();
    with_project(&f, "");
    let cache = f.path(".claude/plugins/cache/m");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{
              "a@m": [ {{ "scope": "user", "installPath": "{0}/a/1.0.0", "version": "1.0.0" }} ],
              "b@m": [ {{ "scope": "user", "installPath": "{0}/b/1.0.0", "version": "1.0.0" }} ]
            }} }}"#,
            cache.display()
        ),
    );
    for name in ["a", "b"] {
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/.claude-plugin/plugin.json"),
            &format!(r#"{{ "name": "{name}" }}"#),
        );
        f.home(
            &format!(".claude/plugins/cache/m/{name}/1.0.0/output-styles/s.md"),
            "---\nname: s\nforce-for-plugin: true\n---\n",
        );
    }
    f.home(".claude/output-styles/mine.md", "---\nname: mine\n---\n");
    f.home(
        ".claude/settings.json",
        r#"{ "outputStyle": "mine", "enabledPlugins": { "a@m": true, "b@m": true } }"#,
    );
    let s = scan(&f.roots);
    let styles = kind(&setup(&s, ToolId::ClaudeCode).kinds, KindId::OutputStyles);
    let in_use: Vec<&str> = styles
        .iter()
        .filter(|i| matches!(&i.detail, Detail::OutputStyle(style) if style.in_use))
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(in_use, ["a:s"]);
    for (switches, expected) in [
        (r#"{"enabledPlugins":{"a@m":false}}"#, "b:s"),
        (r#"{"enabledPlugins":{"a@m":false,"b@m":false}}"#, "mine"),
    ] {
        f.home("work/app/.claude/settings.json", switches);
        let scan = scan(&f.roots);
        let setup = setup(&scan, ToolId::ClaudeCode);
        let kinds =
            layerglass_core::rules::effective_kinds(setup, project(&scan, ToolId::ClaudeCode));
        let selected: Vec<_> = kinds
            .iter()
            .find(|kind| kind.id == KindId::OutputStyles)
            .unwrap()
            .items
            .iter()
            .filter(|item| matches!(&item.detail, Detail::OutputStyle(style) if style.in_use))
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(selected, [expected]);
    }
}

#[test]
fn a_projects_own_settings_dont_approve_its_servers_until_it_is_trusted() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": false }} }} }}"#,
            dir.display()
        ),
    );
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "a": { "command": "a" }, "b": { "command": "b" } } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enableAllProjectMcpServers": true, "disabledMcpjsonServers": ["b"] }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let own = kind(&p.kinds, KindId::Mcp);
    assert_eq!(server_off(named(own, "a")), Some(McpOff::NotApproved));
    assert_eq!(server_off(named(own, "b")), Some(McpOff::Rejected));
}

#[test]
fn a_plugin_installed_for_several_projects_reads_each_ones_own_install() {
    let f = Fixture::new();
    let dir = with_project(&f, "");
    let cache = f.path(".claude/plugins/cache/m/here");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "here@m": [
              {{ "scope": "project", "projectPath": "/elsewhere", "installPath": "{0}/1.0.0", "version": "1.0.0" }},
              {{ "scope": "project", "projectPath": "{1}", "installPath": "{0}/2.0.0", "version": "2.0.0" }}
            ] }} }}"#,
            cache.display(),
            dir.display()
        ),
    );
    for version in ["1.0.0", "2.0.0"] {
        f.home(
            &format!(".claude/plugins/cache/m/here/{version}/.claude-plugin/plugin.json"),
            r#"{ "name": "here" }"#,
        );
        f.home(
            &format!(".claude/plugins/cache/m/here/{version}/skills/s{version}/SKILL.md"),
            &format!("---\nname: s{version}\n---\n"),
        );
    }
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enabledPlugins": { "here@m": true } }"#,
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::ClaudeCode);
    let own: Vec<&str> = kind(&p.kinds, KindId::Skills)
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(own, ["s2.0.0"]);
}

fn codex_project(f: &Fixture, under_it: &str) -> std::path::PathBuf {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!("[projects.\"{}\"]\n{under_it}\n", dir.display()),
    );
    dir
}

#[test]
fn a_codex_project_with_no_trust_level_keeps_no_decision_and_skips_its_config() {
    let f = Fixture::new();
    codex_project(&f, "");
    f.home("work/app/.codex/config.toml", "model = \"small\"\n");
    let s = scan(&f.roots);
    let p = project(&s, ToolId::Codex);
    assert_eq!(p.trust, None);
    match &named(kind(&p.kinds, KindId::CodexConfig), "model").detail {
        Detail::ConfigKey(key) => assert!(key.ignored.is_some()),
        _ => panic!("not a key"),
    }
}

#[test]
fn a_codex_worktree_counts_as_a_git_root() {
    let f = Fixture::new();
    let dir = f.path("work/tree/packages/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    // In a linked worktree, .git is a file that records the repository location.
    f.home("work/tree/.git", "gitdir: /elsewhere/.git/worktrees/tree\n");
    f.home("work/tree/AGENTS.md", "# Root\n");
    f.home("work/tree/packages/app/AGENTS.md", "# App\n");
    let s = scan(&f.roots);
    let p = project(&s, ToolId::Codex);
    let read: Vec<&str> = kind(&p.kinds, KindId::CodexInstructions)
        .iter()
        .filter_map(|i| match &i.detail {
            Detail::Memory(memory) => memory.hint.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(read, ["Root", "App"]);
}

fn codex_hooks(command: &str) -> String {
    format!("[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"{command}\"\n")
}

#[test]
fn a_trusted_codex_project_can_turn_hooks_off_for_itself() {
    let f = Fixture::new();
    codex_project(&f, "trust_level = \"trusted\"\n");
    let global = f.path(".codex/config.toml");
    let text = std::fs::read_to_string(&global).expect("config");
    std::fs::write(&global, format!("{}{text}", codex_hooks("mine"))).expect("write");
    f.home(
        "work/app/.codex/config.toml",
        &format!("[features]\nhooks = false\n{}", codex_hooks("ours")),
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::Codex);
    assert_eq!(
        hook_off(named(kind(&p.kinds, KindId::CodexHooks), "ours")),
        Some(HookOff::FeatureOff)
    );
    assert_eq!(
        hook_off(restated(p, "mine").expect("restated")),
        Some(HookOff::FeatureOff)
    );
    let everywhere = named(
        kind(&setup(&s, ToolId::Codex).kinds, KindId::CodexHooks),
        "mine",
    );
    assert_eq!(hook_off(everywhere), None);
}

#[test]
fn the_administrators_requirements_decide_codex_hooks_before_anyone_else() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!("[features]\nhooks = false\n{}", codex_hooks("mine")),
    );
    f.system(
        "etc/codex/requirements.toml",
        "allow_managed_hooks_only = true\n[features]\nhooks = true\n",
    );
    let s = scan(&f.roots);
    let mine = named(
        kind(&setup(&s, ToolId::Codex).kinds, KindId::CodexHooks),
        "mine",
    );
    // The administrator forces the feature on. The user switch has no effect, and only managed
    // handlers can run.
    assert_eq!(hook_off(mine), Some(HookOff::CodexManagedOnly));
}

#[test]
fn codex_home_in_a_projects_hook_is_the_setups_folder() {
    let f = Fixture::new();
    codex_project(&f, "trust_level = \"trusted\"\n");
    f.home(".codex/check.sh", "#!/bin/sh\n");
    f.home(
        "work/app/.codex/config.toml",
        &codex_hooks("$CODEX_HOME/check.sh"),
    );
    let s = scan(&f.roots);
    let p = project(&s, ToolId::Codex);
    let hook = &kind(&p.kinds, KindId::CodexHooks)[0];
    let found = match &hook.detail {
        Detail::Hook(hook) => hook.uses.iter().any(|u| u.file.is_some()),
        _ => false,
    };
    assert!(found);
}

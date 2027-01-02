//! Codex evaluates trust in the active project separately from the decision to load each .codex
//! directory. All cases scan temporary files.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, MemoryOff, Project, Source, ToolId};
use layerglass_core::{Scan, change_matters, rules, scan};

fn used(f: &Fixture, dir: &str) {
    f.home(
        ".codex/archived_sessions/rollout-here.jsonl",
        &serde_json::json!({
            "type":"session_meta","payload":{"cwd":f.path(dir)}
        })
        .to_string(),
    );
}

fn project(s: &Scan) -> &Project {
    s.report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap()
        .setups[0]
        .projects
        .iter()
        .find(|project| project.used)
        .unwrap()
}

fn level(f: &Fixture, dir: &str, state: Option<bool>) -> String {
    let mut raw = format!("[projects.\"{}\"]\n", f.path(dir).display());
    match state {
        Some(true) => raw.push_str("trust_level=\"trusted\"\n"),
        Some(false) => raw.push_str("trust_level=\"untrusted\"\n"),
        None => {}
    }
    raw
}

fn instruction_off(project: &Project) -> Option<MemoryOff> {
    project
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexInstructions)
        .unwrap()
        .items
        .iter()
        .find_map(|item| match &item.detail {
            Detail::Memory(memory) if item.source == Source::Project => Some(memory.off),
            _ => None,
        })
        .unwrap()
}

fn merged_model(project: &Project) -> Option<&str> {
    project
        .settings
        .as_ref()
        .unwrap()
        .merged
        .iter()
        .find(|row| row.key == "model")
        .map(|row| row.value.as_ref().unwrap().text.as_str())
}

#[test]
fn an_undecided_project_reads_instructions_and_skills_but_waits_for_trust_to_load_dot_codex() {
    let f = Fixture::new();
    used(&f, "work/app");
    f.home("work/app/AGENTS.md", "# Guidance\n");
    f.home(
        "work/app/.agents/skills/local/SKILL.md",
        "---\nname: local\ndescription: Fixture\n---\n",
    );
    f.home("work/app/.codex/config.toml","model=\"from-project\"\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype=\"command\"\ncommand=\"sample\"\n");
    f.home(
        "work/app/.codex/rules/review.rules",
        "prefix_rule(pattern=[\"review\"],decision=\"prompt\")\n",
    );
    for (config, status, load_config, off) in [
        (String::new(), None, false, None),
        (level(&f, "work/app", None), None, false, None),
        (level(&f, "work/app", Some(true)), Some(true), true, None),
        (
            level(&f, "work/app", Some(false)),
            Some(false),
            false,
            Some(MemoryOff::Untrusted),
        ),
        (
            "project_doc_max_bytes=0\n".into(),
            None,
            false,
            Some(MemoryOff::ByteLimit),
        ),
    ] {
        f.home(".codex/config.toml", &config);
        let s = scan(&f.roots);
        let here = project(&s);
        assert_eq!(here.trust, status);
        assert_eq!(instruction_off(here), off);
        assert_eq!(merged_model(here) == Some("from-project"), load_config);
        for kind in [KindId::CodexHooks, KindId::CodexRules] {
            assert_eq!(
                here.kinds
                    .iter()
                    .any(|k| k.id == kind && !k.items.is_empty()),
                load_config
            );
        }
        assert!(
            here.kinds
                .iter()
                .any(|k| k.id == KindId::CodexSkills && k.items.iter().any(|v| v.name == "local"))
        );
        assert_eq!(
            rules::project_rows(s.report(), &[])[0].tools[0].trust,
            status
        );
    }
}

#[test]
fn cwd_records_and_each_configuration_directory_keep_their_own_precedence() {
    let f = Fixture::new();
    let root = "work/repo";
    let mid = "work/repo/pkg";
    let child = "work/repo/pkg/src";
    used(&f, child);
    f.home("work/repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home("work/repo/pkg/src/AGENTS.md", "# Child\n");
    for (folder, model) in [(root, "root"), (mid, "middle"), (child, "child")] {
        f.home(
            &format!("{folder}/.codex/config.toml"),
            &format!("model=\"{model}\"\n"),
        );
        f.home(
            &format!("{folder}/.codex/rules/{model}.rules"),
            "prefix_rule(pattern=[\"sample\"],decision=\"prompt\")\n",
        );
    }
    for (child_record, active, chosen, rule_names) in [
        (
            String::new(),
            Some(true),
            "child",
            vec!["root.rules", "child.rules"],
        ),
        (
            level(&f, child, None),
            None,
            "child",
            vec!["root.rules", "child.rules"],
        ),
        (
            level(&f, child, Some(false)),
            Some(false),
            "root",
            vec!["root.rules"],
        ),
    ] {
        f.home(
            ".codex/config.toml",
            &format!(
                "{}{}{}",
                level(&f, root, Some(true)),
                level(&f, mid, Some(false)),
                child_record
            ),
        );
        let s = scan(&f.roots);
        let here = project(&s);
        assert_eq!(here.trust, active);
        assert_eq!(
            instruction_off(here),
            (active == Some(false)).then_some(MemoryOff::Untrusted)
        );
        assert_eq!(merged_model(here), Some(chosen));
        let names: Vec<_> = here
            .kinds
            .iter()
            .find(|k| k.id == KindId::CodexRules)
            .unwrap()
            .items
            .iter()
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(names, rule_names);
        let rows = rules::project_rows(s.report(), &[]);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r.name == "repo" && !r.tools[0].used));
    }
}

#[test]
fn a_registered_worktree_inherits_its_main_checkout_without_using_an_unverified_pointer() {
    let f = Fixture::new();
    let child = "work/tree/src";
    used(&f, child);
    f.home("work/tree/src/AGENTS.md", "# Worktree\n");
    f.home("work/tree/.codex/config.toml", "model=\"worktree\"\n");
    f.home("work/main/.git/HEAD", "ref: refs/heads/main\n");
    f.home("work/tree/.git", "gitdir: ../main/.git/worktrees/tree\n");
    let back = "work/main/.git/worktrees/tree/gitdir";
    f.home(back, "../../../../tree/.git\n");
    f.home("work/main/.git/worktrees/tree/commondir", "../..\n");
    f.home(".codex/config.toml", &level(&f, "work/main", Some(true)));
    let s = scan(&f.roots);
    assert_eq!(project(&s).trust, Some(true));
    assert_eq!(merged_model(project(&s)), Some("worktree"));
    assert!(change_matters(&s.watch_paths(), &f.path(back)));
    assert!(change_matters(
        &s.watch_paths(),
        &f.path("work/main/.git/worktrees/tree/commondir")
    ));
    f.home(
        ".codex/config.toml",
        &format!(
            "{}{}",
            level(&f, "work/main", Some(false)),
            level(&f, "work/tree", Some(true))
        ),
    );
    let s = scan(&f.roots);
    assert_eq!(project(&s).trust, Some(false));
    assert_eq!(instruction_off(project(&s)), Some(MemoryOff::Untrusted));
    assert_eq!(merged_model(project(&s)), Some("worktree"));
    f.home(".codex/config.toml", &level(&f, "work/main", Some(true)));
    f.home(back, "../../../../other/.git\n");
    let s = scan(&f.roots);
    assert_eq!(project(&s).trust, None);
    assert_eq!(merged_model(project(&s)), None);
    assert_eq!(instruction_off(project(&s)), None);
}

#[cfg(unix)]
#[test]
fn the_canonical_cwd_record_precedes_its_alias_even_if_its_decision_is_empty() {
    let f = Fixture::new();
    f.home("work/repo/AGENTS.md", "# Directory\n");
    f.home("work/repo/.codex/config.toml", "model=\"alias-layer\"\n");
    f.link(&f.path("work/repo"), "work/alias");
    used(&f, "work/alias");
    f.home(
        ".codex/config.toml",
        &format!(
            "{}{}",
            level(&f, "work/alias", Some(true)),
            level(&f, "work/repo", None)
        ),
    );
    let s = scan(&f.roots);
    assert_eq!(project(&s).trust, None);
    assert_eq!(merged_model(project(&s)), Some("alias-layer"));
}

#[test]
fn a_layer_needs_trust_before_its_project_records_can_affect_instructions() {
    let f = Fixture::new();
    let dir = "work/app";
    used(&f, dir);
    f.home("work/app/AGENTS.md", "# Project\n");
    f.home(".codex/config.toml", "");
    f.home(
        "work/app/.codex/config.toml",
        &format!("model=\"local\"\n{}", level(&f, dir, Some(true))),
    );
    let snapshot = scan(&f.roots);
    assert_eq!(project(&snapshot).trust, None);
    assert_eq!(merged_model(project(&snapshot)), None);
    f.home(".codex/config.toml", &level(&f, dir, Some(true)));
    f.home(
        "work/app/.codex/config.toml",
        &format!("model=\"local\"\n{}", level(&f, dir, Some(false))),
    );
    let snapshot = scan(&f.roots);
    assert_eq!(project(&snapshot).trust, Some(false));
    assert_eq!(merged_model(project(&snapshot)), Some("local"));
    assert_eq!(
        instruction_off(project(&snapshot)),
        Some(MemoryOff::Untrusted)
    );
}

#[test]
fn a_home_repository_can_supply_trust_without_becoming_a_project() {
    let f = Fixture::new();
    used(&f, "work/app");
    f.home(".git/HEAD", "ref: refs/heads/main\n");
    f.home(".codex/config.toml", &level(&f, "", Some(true)));
    f.home("work/app/.codex/config.toml", "model=\"local\"\n");
    let snapshot = scan(&f.roots);
    assert_eq!(project(&snapshot).trust, Some(true));
    assert_eq!(merged_model(project(&snapshot)), Some("local"));
    let user = snapshot
        .report()
        .files
        .iter()
        .find(|file| file.path == "~/.codex/config.toml")
        .unwrap();
    assert!(
        project(&snapshot)
            .kinds
            .iter()
            .flat_map(|kind| &kind.items)
            .all(|item| item.file != user.id)
    );
    assert_eq!(rules::project_rows(snapshot.report(), &[]).len(), 1);
}

fn role_setup(s: &Scan) -> &layerglass_core::model::Setup {
    &s.report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap()
        .setups[0]
}

#[test]
fn declared_roles_supply_metadata_before_directory_discovery() {
    let f = Fixture::new();
    f.home(".codex/config.toml","[agents.hinted]\nconfig_file='agents/z.toml'\ndescription='Hint'\n[agents.outside]\nconfig_file='other/role.toml'\ndescription='Outside'\n[agents.plain]\ndescription='Only in config'");
    f.home(".codex/agents/z.toml", "model='example'");
    f.home(
        ".codex/other/role.toml",
        "name='chosen'\ndescription='From file'",
    );
    f.home(
        ".codex/agents/a.toml",
        "name='hinted'\ndescription='Discovered'\ndeveloper_instructions='Work'",
    );
    let s = scan(&f.roots);
    let rows = &role_setup(&s)
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexSubagents)
        .unwrap()
        .items;
    assert_eq!(rows.len(), 3);
    let get = |name: &str| {
        rows.iter().find_map(|i| match &i.detail {
            Detail::Subagent(a) if i.name == name && a.skip.is_none() => a.description.as_deref(),
            _ => None,
        })
    };
    assert_eq!(get("hinted"), Some("Hint"));
    assert_eq!(get("chosen"), Some("From file"));
    assert!(rows.iter().any(|i|matches!(&i.detail, Detail::Subagent(a) if a.skip==Some(layerglass_core::model::AgentSkip::Overridden))));
}

#[test]
fn roles_load_from_system_subdirectories_and_trusted_ancestors() {
    let f = Fixture::new();
    used(&f, "app/sub");
    f.home(".codex/config.toml", &level(&f, "app", Some(true)));
    f.home("app/.git/HEAD", "ref: refs/heads/main\n");
    let data = "description='Work'\ndeveloper_instructions='Test'\n";
    f.system("etc/codex/agents/s.toml", &format!("{data}name='system'"));
    f.home(
        ".codex/agents/team/user.toml",
        &format!("{data}name='nested'"),
    );
    f.home("app/.codex/agents/p.toml", &format!("{data}name='parent'"));
    f.home(
        "app/sub/.codex/agents/c.toml",
        &format!("{data}name='child'"),
    );
    let s = scan(&f.roots);
    let kinds = rules::effective_kinds(role_setup(&s), project(&s));
    let mut names: Vec<_> = kinds
        .iter()
        .filter(|k| k.id == KindId::CodexSubagents)
        .flat_map(|k| &k.items)
        .map(|i| i.name.as_str())
        .collect();
    names.sort();
    assert_eq!(names, ["child", "nested", "parent", "system"]);
}

#[test]
fn roles_inherit_descriptions_without_mutating_the_tool_page() {
    use layerglass_core::model::AgentSkip;
    let f = Fixture::new();
    used(&f, "app");
    f.home(".codex/config.toml", &level(&f, "app", Some(true)));
    for name in ["same", "broken"] {
        f.home(
            &format!(".codex/agents/{name}.toml"),
            &format!("name='{name}'\ndescription='User'\ndeveloper_instructions='Test'"),
        );
    }
    f.home(
        "app/.codex/agents/p.toml",
        "name='same'\ndeveloper_instructions='Test'",
    );
    f.home(
        "app/.codex/agents/b.toml",
        "name='broken'\ndescription=' '\ndeveloper_instructions='Test'",
    );
    let s = scan(&f.roots);
    let setup = role_setup(&s);
    let kinds = rules::effective_kinds(setup, project(&s));
    let get = |name: &str, source| {
        kinds
            .iter()
            .flat_map(|k| &k.items)
            .find_map(|i| match &i.detail {
                Detail::Subagent(a) if i.name == name && i.source == source => Some(a),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(get("same", Source::User).skip, Some(AgentSkip::Overridden));
    assert_eq!(
        get("same", Source::Project).description.as_deref(),
        Some("User")
    );
    assert_eq!(get("same", Source::Project).skip, None);
    assert_eq!(get("broken", Source::User).skip, None);
    assert_eq!(
        get("broken", Source::Project).skip,
        Some(AgentSkip::NoDescription)
    );
    assert!(
        setup
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .all(|i| !matches!(&i.detail,Detail::Subagent(a) if a.skip.is_some()))
    );
}

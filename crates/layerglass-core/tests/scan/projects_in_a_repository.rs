//! Records projects in Git repository subdirectories or worktrees and checks which sources the tool
//! loads from the repository root under its own rules. The tests read .git to locate the
//! repository.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, FileRole, Item, Kind, KindId, Project, Source, ToolId};
use layerglass_core::{Scan, scan};

fn project<'a>(s: &'a Scan, name: &str) -> &'a Project {
    s.report().tools[0].setups[0]
        .projects
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn kind(kinds: &[Kind], id: KindId) -> &[Item] {
    kinds
        .iter()
        .find(|k| k.id == id)
        .map_or(&[], |k| k.items.as_slice())
}

fn names(p: &Project, id: KindId) -> Vec<&str> {
    kind(&p.kinds, id).iter().map(|i| i.name.as_str()).collect()
}

/// Creates Claude Code project records with a separate `hasTrustDialogAccepted` value for each
/// directory.
fn recorded(f: &Fixture, folders: &[(&str, Option<bool>)]) {
    let list: Vec<String> = folders
        .iter()
        .map(|(rel, trust)| {
            let dir = f.path(rel);
            std::fs::create_dir_all(&dir).expect("dir");
            let keys = trust.map_or(String::new(), |t| {
                format!(r#""hasTrustDialogAccepted": {t}"#)
            });
            format!(r#""{}": {{ {keys} }}"#, dir.display())
        })
        .collect();
    f.home(
        ".claude.json",
        &format!(r#"{{ "projects": {{ {} }} }}"#, list.join(", ")),
    );
}

fn repository(f: &Fixture, rel: &str) {
    std::fs::create_dir_all(f.path(&format!("{rel}/.git"))).expect("git");
}

fn worktree(f: &Fixture, rel: &str, main: &str) {
    let target = f.path(&format!("{main}/.git/worktrees/x"));
    std::fs::create_dir_all(&target).expect("worktrees");
    f.home(
        &format!("{rel}/.git"),
        &format!("gitdir: {}\n", target.display()),
    );
}

#[test]
fn trust_kept_for_the_repository_covers_a_folder_in_it() {
    let f = Fixture::new();
    repository(&f, "repo");
    recorded(
        &f,
        &[
            ("repo", Some(true)),
            ("repo/sub", Some(false)),
            ("other", Some(false)),
        ],
    );
    let s = scan(&f.roots);
    assert_eq!(project(&s, "sub").trust, Some(true));
    assert_eq!(project(&s, "other").trust, Some(false));
}

#[test]
fn trust_kept_for_the_main_checkout_covers_its_worktrees() {
    let f = Fixture::new();
    repository(&f, "repo");
    worktree(&f, "trees/x", "repo");
    recorded(&f, &[("repo", Some(true)), ("trees/x", Some(false))]);
    let s = scan(&f.roots);
    assert_eq!(project(&s, "x").trust, Some(true));
}

#[test]
fn a_worktree_with_a_relative_git_file_finds_its_main_checkout() {
    let f = Fixture::new();
    repository(&f, "repo");
    std::fs::create_dir_all(f.path("repo/.git/worktrees/x")).expect("worktrees");
    f.home("trees/x/.git", "gitdir: ../../repo/.git/worktrees/x\n");
    recorded(&f, &[("repo", Some(true)), ("trees/x", Some(false))]);
    let s = scan(&f.roots);
    assert_eq!(project(&s, "x").trust, Some(true));
}

#[test]
fn outside_a_repository_trust_covers_what_is_below_but_not_a_repository_in_it() {
    let f = Fixture::new();
    repository(&f, "work/clone");
    recorded(
        &f,
        &[
            ("work", Some(true)),
            ("work/plain/sub", Some(false)),
            ("work/clone", Some(false)),
        ],
    );
    let s = scan(&f.roots);
    assert_eq!(project(&s, "sub").trust, Some(true));
    assert_eq!(project(&s, "clone").trust, Some(false));
}

#[test]
fn the_local_settings_are_at_the_repositorys_root_over_a_file_an_earlier_version_left() {
    let f = Fixture::new();
    repository(&f, "repo");
    recorded(&f, &[("repo/sub", Some(true))]);
    f.home("repo/.claude/settings.local.json", r#"{ "model": "root" }"#);
    f.home(
        "repo/sub/.claude/settings.local.json",
        r#"{ "model": "left-behind" }"#,
    );
    // Locate shared configuration files relative to the project directory.
    f.home("repo/.claude/settings.json", r#"{ "effortLevel": "high" }"#);
    let s = scan(&f.roots);
    let p = project(&s, "sub");
    let settings = p
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .expect("settings");
    let paths: Vec<&str> = settings
        .files
        .iter()
        .map(|id| {
            let meta = s.report().files.iter().find(|m| m.id == *id).expect("file");
            assert_eq!(meta.role, Some(FileRole::LocalSettings));
            meta.path.as_str()
        })
        .collect();
    assert!(paths[0].ends_with("repo/sub/.claude/settings.local.json"));
    assert!(paths[1].ends_with("repo/.claude/settings.local.json"));
    assert!(!settings.items.iter().any(|i| i.name == "effortLevel"));
    assert_eq!(settings.items.last().map(|i| i.source), Some(Source::Local));
}

#[test]
fn a_worktree_uses_the_main_checkouts_local_settings() {
    let f = Fixture::new();
    repository(&f, "repo");
    worktree(&f, "trees/x", "repo");
    recorded(&f, &[("trees/x", Some(true))]);
    f.home(
        "repo/.claude/settings.local.json",
        r#"{ "skillOverrides": {} }"#,
    );
    let s = scan(&f.roots);
    let settings = kind(&project(&s, "x").kinds, KindId::Settings);
    assert_eq!(settings.len(), 1);
}

#[test]
fn a_repository_at_the_home_folder_keeps_the_local_file_in_the_project() {
    let f = Fixture::new();
    repository(&f, ".");
    recorded(&f, &[("sub", Some(true))]);
    f.home(".claude/settings.local.json", r#"{ "model": "home" }"#);
    let s = scan(&f.roots);
    assert!(kind(&project(&s, "sub").kinds, KindId::Settings).is_empty());
}

#[test]
fn auto_memory_is_one_folder_for_a_repository() {
    let f = Fixture::new();
    repository(&f, "repo");
    recorded(&f, &[("repo/sub", Some(true))]);
    let root = f.path("repo");
    let keyed: String = root
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    f.home(
        &format!(".claude/projects/{keyed}/memory/MEMORY.md"),
        "# Index\n",
    );
    let s = scan(&f.roots);
    let p = project(&s, "sub");
    let memory = kind(&p.kinds, KindId::ClaudeMd);
    assert!(memory.iter().any(|i| i.source == Source::AutoMemory));
}

#[test]
fn skills_agents_styles_and_workflows_are_read_up_to_the_root_the_closest_of_a_name() {
    let f = Fixture::new();
    repository(&f, "repo");
    recorded(&f, &[("repo/sub", Some(true))]);
    for (rel, description) in [("repo", "root"), ("repo/sub", "near")] {
        f.home(
            &format!("{rel}/.claude/skills/{description}/SKILL.md"),
            &format!("---\nname: {description}\n---\n"),
        );
        f.home(
            &format!("{rel}/.claude/agents/same.md"),
            &format!("---\nname: same\ndescription: {description}\n---\n"),
        );
        f.home(
            &format!("{rel}/.claude/output-styles/same.md"),
            &format!("---\nname: same\ndescription: {description}\n---\n"),
        );
    }
    // Configuration above the repository root is outside this repository's search scope.
    f.home(".claude/skills/far/SKILL.md", "---\nname: far\n---\n");
    let s = scan(&f.roots);
    let p = project(&s, "sub");
    let mut skills = names(p, KindId::Skills);
    skills.sort_unstable();
    assert_eq!(skills, ["near", "root"]);
    let agents = kind(&p.kinds, KindId::Subagents);
    assert_eq!(agents.len(), 1);
    match &agents[0].detail {
        Detail::Subagent(agent) => assert_eq!(agent.description.as_deref(), Some("near")),
        _ => panic!("not a subagent"),
    }
    let styles = kind(&p.kinds, KindId::OutputStyles);
    assert_eq!(styles.len(), 1);
    match &styles[0].detail {
        Detail::OutputStyle(style) => assert_eq!(style.description.as_deref(), Some("near")),
        _ => panic!("not a style"),
    }
}

#[test]
fn a_nearer_subagent_claude_code_skips_doesnt_hide_a_farther_one_of_its_name() {
    let f = Fixture::new();
    repository(&f, "repo");
    recorded(&f, &[("repo/sub", Some(true))]);
    f.home(
        "repo/.claude/agents/same.md",
        "---\nname: same\ndescription: root\n---\n",
    );
    // Claude Code skips subagents without descriptions.
    f.home("repo/sub/.claude/agents/same.md", "---\nname: same\n---\n");
    let s = scan(&f.roots);
    let agents = kind(&project(&s, "sub").kinds, KindId::Subagents);
    let loaded: Vec<Option<&str>> = agents
        .iter()
        .filter_map(|i| match &i.detail {
            Detail::Subagent(agent) if agent.skip.is_none() => Some(agent.description.as_deref()),
            _ => None,
        })
        .collect();
    assert_eq!(loaded, [Some("root")]);
    assert_eq!(agents.len(), 2, "the skipped one is still listed");
}

#[test]
fn a_worktree_with_no_skills_uses_the_main_checkouts() {
    let f = Fixture::new();
    repository(&f, "repo");
    worktree(&f, "trees/x", "repo");
    recorded(&f, &[("trees/x", Some(true))]);
    f.home(
        "repo/.claude/skills/main/SKILL.md",
        "---\nname: main\n---\n",
    );
    let s = scan(&f.roots);
    assert_eq!(names(project(&s, "x"), KindId::Skills), ["main"]);
}

#[test]
fn a_home_folder_kept_in_git_is_still_the_setup_and_not_the_projects() {
    let f = Fixture::new();
    repository(&f, ".");
    recorded(&f, &[("notes", Some(true))]);
    f.home(".claude/skills/mine/SKILL.md", "---\nname: mine\n---\n");
    f.home(".claude/agents/a.md", "---\nname: a\ndescription: d\n---\n");
    let s = scan(&f.roots);
    let p = project(&s, "notes");
    assert!(names(p, KindId::Skills).is_empty());
    assert!(names(p, KindId::Subagents).is_empty());
}

#[test]
fn a_codex_project_reads_agents_skills_up_to_the_root() {
    let f = Fixture::new();
    repository(&f, "repo");
    let dir = f.path("repo/sub");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    f.home("repo/.agents/skills/up/SKILL.md", "---\nname: up\n---\n");
    let s = scan(&f.roots);
    let p = &s
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .expect("codex")
        .setups[0]
        .projects[0];
    assert_eq!(names(p, KindId::CodexSkills), ["up"]);
}

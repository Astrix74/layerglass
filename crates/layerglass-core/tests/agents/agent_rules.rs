#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "../tool_reports/cases.rs"]
mod cases;

use crate::fixtures::Fixture;
use layerglass_core::{NoPreferences, PreviewDirectory, model::ToolId, scan, scan_with_preview};
use std::sync::Arc;

#[test]
fn all_seven_tools_use_registered_rules_and_settings_only() {
    let f = Fixture::new();
    cases::prepare(&f, "all");
    f.home(".codex/auth.json", r#"{"token":"fake"}"#);
    f.home(".claude/.credentials.json", "{}");
    f.home(".codex/AGENTS.override.md", "password=synthetic_secret\n");
    let scan = scan(&f.roots);
    let mut count = 0;
    for tool in &scan.report().tools {
        let setup = &tool.setups[0];
        let rules = scan.known(&setup.id, None).rules;
        let files = scan.own_files(&setup.id, None);
        assert!(!rules.is_empty(), "no rules for {:?}", tool.id);
        assert!(
            rules.iter().any(|r| !r.text.is_empty()),
            "no rule text for {:?}: {rules:?}",
            tool.id
        );
        assert!(
            files
                .iter()
                .any(|file| rules.iter().any(|r| &r.path == file)),
            "no rule backup for {:?}: {files:?}",
            tool.id
        );
        assert!(!format!("{rules:?}").contains("synthetic_secret"));
        assert!(!files.iter().any(|path| layerglass_core::sensitive(path)));
        assert!(scan.own_files(&setup.id, Some("missing")).is_empty());
        count += 1;
    }
    assert_eq!(count, 7);
}

#[test]
fn inline_prompt_does_not_include_the_rest_of_the_manifest() {
    let f = Fixture::new();
    cases::prepare(&f, "kimi");
    let scan = scan(&f.roots);
    let inline = scan
        .report()
        .tools
        .iter()
        .flat_map(|tool| &tool.setups)
        .flat_map(|setup| scan.known(&setup.id, None).rules)
        .find(|r| r.shown.ends_with("kimi.plugin.json"))
        .unwrap();
    assert_eq!(inline.text, "Be brief.");
}

#[test]
fn project_rules_include_conditions_and_global_context_but_backups_stay_in_scope() {
    let f = Fixture::new();
    cases::prepare(&f, "claude");
    f.home(
        "repo/.claude/rules/test.md",
        "---\npaths:\n  - 'src/**'\n---\ncheck the tests",
    );
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let scan = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&preview), |_| {});
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::ClaudeCode)
        .unwrap()
        .setups[0];
    let project = Some(setup.projects[0].id.as_str());
    let rules = scan.known(&setup.id, project).rules;
    assert!(
        rules
            .iter()
            .any(|r| r.projects.is_empty() && r.shown == "~/.claude/CLAUDE.md")
    );
    assert!(
        rules
            .iter()
            .any(|r| r.projects.first().map(String::as_str) == project && r.shown == "CLAUDE.md")
    );
    assert!(
        rules
            .iter()
            .any(|r| r.loads.is_none() && r.note.as_ref().is_some_and(|n| n.contains("src/**")))
    );
    let own = scan.own_files(&setup.id, project);
    assert!(own.contains(&f.path("repo/.claude/settings.json")));
    assert!(!own.contains(&f.path(".claude/CLAUDE.md")));
}

#[test]
fn skills_and_hooks_are_listed_with_their_place_state_and_purpose() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/weekly/SKILL.md",
        "---\nname: weekly\ndescription: Write the weekly report\n---\nsteps",
    );
    f.home(
        ".claude/skills/hidden/SKILL.md",
        "---\nname: hidden\ndescription: Not in use\n---\nsteps",
    );
    f.home(
        ".claude/settings.json",
        r#"{"skillOverrides":{"hidden":"off"}}"#,
    );
    f.home(
        "repo/.claude/settings.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"API_KEY=synthetic_secret make check"}]}]}}"#,
    );
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let scan = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&preview), |_| {});
    let setup = &scan.report().tools[0].setups[0];
    let project = setup.projects[0].id.as_str();
    let helpers = scan.known(&setup.id, Some(project)).helpers;
    let find = |name: &str| helpers.iter().find(|h| h.name.contains(name)).unwrap();
    let weekly = find("weekly");
    assert_eq!((weekly.kind, weekly.loads), ("skill", Some(true)));
    assert_eq!(weekly.shown, "~/.claude/skills/weekly/SKILL.md");
    assert!(weekly.projects.is_empty());
    assert_eq!(weekly.about.as_deref(), Some("Write the weekly report"));
    assert_eq!(find("hidden").loads, Some(false));
    let hook = helpers.iter().find(|h| h.kind == "hook").unwrap();
    assert_eq!(hook.shown, ".claude/settings.json");
    assert_eq!(hook.projects, [project]);
    assert_eq!(hook.name, "Stop");
    assert_eq!(
        hook.about.as_deref(),
        Some("API_KEY=•••••••• make ••••••••")
    );
    assert!(!format!("{helpers:?}").contains("synthetic_secret"));
    let personal = scan.known(&setup.id, None).helpers;
    assert!(
        personal
            .iter()
            .all(|h| h.projects.is_empty() && h.kind == "skill")
    );
}

#[test]
fn a_hook_shows_when_and_what_it_runs_without_its_arguments() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"hooks":{"PreToolUse":[
            {"matcher":"Bash","hooks":[
                {"type":"command","command":"\"$CLAUDE_PROJECT_DIR\"/.claude/hooks/no-npm.sh --strict"},
                {"type":"command","command":"python3 ~/.claude/hooks/check.py synthetic_secret"},
                {"type":"command"},
                {"type":"command","command":"node","args":["~/.claude/hooks/check.js","--strict","synthetic_secret"]},
                {"type":"command","command":"npm run lint"},
                {"type":"unknown","command":"node"}]},
            {"matcher":"Edit|Write","hooks":[
                {"type":"command","command":"jq -r .x | grep -q '^npm ' && deploy -u me:synthetic_secret"},
                {"type":"http","url":"https://hooks.example/synthetic_secret"}]}]}}"#,
    );
    let scan = scan(&f.roots);
    let setup = &scan.report().tools[0].setups[0];
    let helpers = scan.known(&setup.id, None).helpers;
    let shown: Vec<_> = helpers
        .iter()
        .map(|h| (h.name.as_str(), h.loads, h.about.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "PreToolUse: Bash",
                Some(true),
                "$CLAUDE_PROJECT_DIR/.claude/hooks/no-npm.sh --strict"
            ),
            (
                "PreToolUse: Bash",
                Some(true),
                "python3 ~/.claude/hooks/check.py ••••••••"
            ),
            ("PreToolUse: Bash", Some(false), "command"),
            (
                "PreToolUse: Bash",
                Some(true),
                "node ~/.claude/hooks/check.js --strict ••••••••"
            ),
            ("PreToolUse: Bash", Some(true), "npm run lint"),
            ("PreToolUse: Bash", Some(false), "unknown"),
            (
                "PreToolUse: Edit|Write",
                Some(true),
                "jq -r •••••••• | grep -q '^npm ' && deploy -u ••••••••"
            ),
            ("PreToolUse: Edit|Write", Some(true), "http"),
        ]
    );
}

#[test]
fn personal_items_are_listed_once_unless_projects_treat_them_differently() {
    use layerglass_core::agents::{Known, KnownHelper};

    let helper = |name: &str, projects: &[&str], loads| KnownHelper {
        kind: "skill",
        name: name.into(),
        shown: name.into(),
        projects: projects.iter().map(|id| (*id).to_owned()).collect(),
        loads: Some(loads),
        about: None,
    };
    let part = |id: &str, helpers| {
        let rules = Vec::new();
        (id.to_owned(), Known { rules, helpers })
    };
    let known = Known::across(vec![
        part(
            "a",
            vec![
                helper("same", &[], true),
                helper("off", &[], false),
                helper("own", &["a"], true),
            ],
        ),
        part(
            "b",
            vec![helper("same", &[], true), helper("off", &[], true)],
        ),
        part(
            "c",
            vec![
                helper("same", &[], true),
                helper("off", &[], true),
                helper("plugin", &[], true),
            ],
        ),
    ]);
    assert_eq!(
        known.helpers,
        [
            helper("same", &[], true),
            helper("off", &["a"], false),
            helper("own", &["a"], true),
            helper("off", &["b", "c"], true),
            helper("plugin", &["c"], true),
        ]
    );
}

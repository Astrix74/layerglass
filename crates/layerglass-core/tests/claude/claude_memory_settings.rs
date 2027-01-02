//! Effective settings determine instruction mode, exclusion rules, and the auto memory directory.
//! All files use a temporary root.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Item, KindId, MemoryOff};
use layerglass_core::{Scan, scan};

fn project(fx: &Fixture) {
    fx.home("work/app/marker.txt", "fixture");
    fx.home(".claude.json", &serde_json::json!({"projects": {fx.path("work/app").to_str().unwrap(): {"hasTrustDialogAccepted": true, "lastSessionId": "fixture"}}}).to_string());
}

fn memories(scan: &Scan) -> Vec<Item> {
    let setup = &scan.report().tools[0].setups[0];
    layerglass_core::rules::effective_kinds(setup, &setup.projects[0])
        .into_iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap()
        .items
}

fn off(item: &Item) -> Option<MemoryOff> {
    let Detail::Memory(memory) = &item.detail else {
        panic!("memory");
    };
    memory.off
}

#[test]
fn an_active_import_survives_exclusion_of_the_first_parent_and_keeps_its_children() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/CLAUDE.md", "@shared.md");
    fx.home(".claude/rules/also.md", "@../shared.md");
    fx.home(".claude/shared.md", "@leaf.md");
    fx.home(".claude/leaf.md", "@./missing.md");
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"claudeMdExcludes":["**/CLAUDE.md"]}"#,
    );
    let data = scan(&fx.roots);
    let report = data.report();
    let setup = &report.tools[0].setups[0];
    let config = layerglass_core::rules::project_configuration(report, setup, &setup.projects[0]);
    let kind = config
        .kinds
        .iter()
        .find(|k| k.id == KindId::ClaudeMd)
        .unwrap();
    let order = layerglass_core::rules::read_order(kind);
    let item = |name: &str| kind.items.iter().find(|i| i.name == name).unwrap();
    let shared = item("shared.md");
    assert_eq!(off(shared), None);
    let Detail::Memory(memory) = &shared.detail else {
        panic!("memory")
    };
    assert_eq!(memory.parent.as_deref(), Some(item("also.md").id.as_str()));
    assert_eq!(order.idle, [item("CLAUDE.md").id.clone()]);
    assert_eq!(
        order.now.iter().map(|s| &s.item).collect::<Vec<_>>(),
        [&item("also.md").id, &shared.id, &item("leaf.md").id]
    );
    assert!(
        config
            .files
            .iter()
            .any(|f| f.file == shared.file && !f.idle)
    );
    assert!(
        config
            .diagnostics
            .iter()
            .any(|d| d.source.file == item("leaf.md").file)
    );
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"claudeMdExcludes":["**/shared.md"]}"#,
    );
    let items = memories(&scan(&fx.roots));
    assert!(
        items
            .iter()
            .filter(|i| i.name == "shared.md" || i.name == "leaf.md")
            .all(|i| off(i) == Some(MemoryOff::Excluded))
    );
}

#[test]
fn inactive_and_active_imports_share_one_target_in_either_discovery_order() {
    for exclude_first in [false, true] {
        let fx = Fixture::new();
        project(&fx);
        fx.home("work/app/CLAUDE.md", "@shared.md");
        if exclude_first {
            fx.home(
                "work/app/.claude/settings.json",
                r#"{"claudeMdExcludes":["**/CLAUDE.md"]}"#,
            );
            fx.home("work/app/CLAUDE.local.md", "@shared.md");
        } else {
            fx.home("work/app/AGENTS.md", "@shared.md");
        }
        fx.home("work/app/shared.md", "# Instructions");
        let items = memories(&scan(&fx.roots));
        let targets: Vec<_> = items.iter().filter(|i| i.name == "shared.md").collect();
        assert_eq!(targets.len(), 1);
        assert_eq!(off(targets[0]), None);
        for parent in items.iter().filter(|i| i.name != "shared.md") {
            assert_eq!(
                parent.uses()[0].item.as_deref(),
                Some(targets[0].id.as_str())
            );
        }
    }
}

#[test]
fn newly_created_ancestor_instructions_and_auto_memory_trigger_a_rescan() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(
        ".claude/settings.json",
        r#"{"autoMemoryDirectory":"~/work/notes"}"#,
    );
    let data = scan(&fx.roots);
    let watches = data.watch_paths();
    let folder = fx.path("work");
    assert!(watches.iter().any(|w| w.path == folder && !w.tree));
    for name in [
        "CLAUDE.md",
        "CLAUDE.local.md",
        "AGENTS.md",
        ".claude",
        "notes",
    ] {
        assert!(
            layerglass_core::change_matters(&watches, &folder.join(name)),
            "{name}"
        );
    }
    assert!(!layerglass_core::change_matters(
        &watches,
        &folder.join("readme.md")
    ));
}

#[test]
fn a_project_recomputes_personal_instruction_status_when_the_mode_changes() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/CLAUDE.md", "# Personal\n@child.md\n");
    fx.home(".claude/child.md", "# Imported\n");
    fx.home("work/app/CLAUDE.md", "# Project\n");
    fx.home(
        ".claude/settings.json",
        r#"{"pluginConfigs":{"cc-plugin-agents-md@builtin":{"options":{"instructionFiles":"managed-only"}}}}"#,
    );
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"enabledPlugins":{"cc-plugin-agents-md@builtin":false}}"#,
    );
    let scan = scan(&fx.roots);
    let personal: Vec<_> = memories(&scan)
        .into_iter()
        .filter(|item| item.source == layerglass_core::model::Source::User)
        .collect();
    assert_eq!(personal.len(), 2);
    assert!(personal.iter().all(|item| off(item).is_none()));
}

#[test]
fn instruction_modes_and_old_builtin_id_select_the_same_files() {
    for (mode, selected) in [
        ("claude-md-or-agents-md", vec!["CLAUDE.md"]),
        ("claude-md-and-agents-md", vec!["CLAUDE.md", "AGENTS.md"]),
        ("claude-md", vec!["CLAUDE.md"]),
        ("managed-only", vec![]),
    ] {
        for id in ["cc-plugin-agents-md@builtin", "agents-md@builtin"] {
            let fx = Fixture::new();
            project(&fx);
            fx.home(
                ".claude/settings.json",
                &serde_json::json!({"pluginConfigs":{id:{"options":{"instructionFiles":mode}}}})
                    .to_string(),
            );
            fx.home("work/app/CLAUDE.md", "# Claude");
            fx.home("work/app/AGENTS.md", "# Agents");
            let items = memories(&scan(&fx.roots));
            let active: Vec<_> = items
                .iter()
                .filter(|item| off(item).is_none())
                .map(|item| item.name.as_str())
                .collect();
            assert_eq!(active, selected, "{mode} {id}");
            assert_eq!(items.len(), 2);
        }
    }
}

#[test]
fn both_mode_deduplicates_an_agents_file_already_imported() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/settings.json", r#"{"pluginConfigs":{"cc-plugin-agents-md@builtin":{"options":{"instructionFiles":"claude-md-and-agents-md"}}}}"#);
    fx.home("work/app/CLAUDE.md", "@AGENTS.md");
    fx.home("work/app/AGENTS.md", "# Agents");
    let items = memories(&scan(&fx.roots));
    assert_eq!(
        items.iter().filter(|item| item.name == "AGENTS.md").count(),
        1
    );
    let Detail::Memory(claude) = &items[0].detail else {
        panic!("memory");
    };
    assert_eq!(claude.uses[0].item.as_deref(), Some(items[1].id.as_str()));
}

#[test]
fn default_mode_keeps_the_active_agents_import_without_an_inactive_duplicate() {
    let fx = Fixture::new();
    project(&fx);
    fx.home("work/app/CLAUDE.md", "@AGENTS.md\n");
    fx.home("work/app/AGENTS.md", "# Shared instructions\n");
    let items = memories(&scan(&fx.roots));
    let agents: Vec<_> = items
        .iter()
        .filter(|item| item.name == "AGENTS.md")
        .collect();
    assert_eq!(agents.len(), 1);
    assert_eq!(off(agents[0]), None);
    let Detail::Memory(memory) = &agents[0].detail else {
        panic!("no import");
    };
    assert_eq!(memory.parent.as_deref(), Some(items[0].id.as_str()));
}

#[test]
fn a_project_setting_cannot_override_the_personal_instruction_file_mode() {
    let fx = Fixture::new();
    project(&fx);
    fx.home("work/app/CLAUDE.md", "# Claude");
    fx.home("work/app/AGENTS.md", "# Agents");
    for (path, mode) in [
        (".claude/settings.json", "claude-md-and-agents-md"),
        ("work/app/.claude/settings.json", "managed-only"),
    ] {
        fx.home(
            path,
            &serde_json::json!({"pluginConfigs": {
                "cc-plugin-agents-md@builtin": {"options": {"instructionFiles":mode}}
            }})
            .to_string(),
        );
    }
    let items = memories(&scan(&fx.roots));
    assert_eq!(
        items
            .iter()
            .filter(|item| off(item).is_none())
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["CLAUDE.md", "AGENTS.md"]
    );
}

#[test]
fn a_package_mention_in_auto_memory_does_not_raise_a_file_warning() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(
        ".claude/settings.json",
        r#"{"autoMemoryDirectory":"~/notes"}"#,
    );
    fx.home(
        "notes/MEMORY.md",
        "Playwright is @playwright/test 1.64.1.\nRead @docs/available.\nRead @./missing-notes.\nRead @docs/missing.md.\n",
    );
    fx.home("notes/docs/available", "An existing extensionless note.");
    let scan = scan(&fx.roots);
    let items = memories(&scan);
    let item = items.iter().find(|item| item.name == "MEMORY.md").unwrap();
    let Detail::Memory(memory) = &item.detail else {
        panic!("no memory");
    };
    assert_eq!(
        memory
            .uses
            .iter()
            .map(|u| u.text.as_str())
            .collect::<Vec<_>>(),
        ["@docs/available", "@./missing-notes", "@docs/missing.md"]
    );
    assert!(memory.uses[0].file.is_some());
    let report = scan.report();
    let setup = &report.tools[0].setups[0];
    let configuration =
        layerglass_core::rules::project_configuration(report, setup, &setup.projects[0]);
    let mut warning_lines: Vec<_> = configuration
        .diagnostics
        .iter()
        .filter(|issue| issue.source.file == item.file)
        .filter_map(|issue| issue.source.lines.as_ref().map(|lines| lines.from))
        .collect();
    warning_lines.sort_unstable();
    assert_eq!(warning_lines, [3, 4]);
    let view = scan.read_file(&item.file).unwrap();
    assert_eq!(
        view.marks
            .iter()
            .filter(|mark| mark.kind == layerglass_core::model::MarkKind::Missing)
            .count(),
        2
    );
}

#[test]
fn project_exclusions_restate_personal_files_and_keep_managed_instructions() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/CLAUDE.md", "# Personal\n@child.md");
    fx.home(".claude/child.md", "# Child");
    fx.system(
        "Library/Application Support/ClaudeCode/CLAUDE.md",
        "# Managed",
    );
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"claudeMdExcludes":["**/CLAUDE.md"]}"#,
    );
    let scan = scan(&fx.roots);
    let items = memories(&scan);
    assert!(
        items
            .iter()
            .filter(|item| item.source == layerglass_core::model::Source::User)
            .all(|item| off(item) == Some(MemoryOff::Excluded))
    );
    assert_eq!(
        off(items
            .iter()
            .find(|item| item.source == layerglass_core::model::Source::Managed)
            .unwrap()),
        None
    );
    let setup = &scan.report().tools[0].setups[0];
    let files = layerglass_core::rules::effective_files(setup, &setup.projects[0]);
    for item in items
        .iter()
        .filter(|item| item.source == layerglass_core::model::Source::User)
    {
        assert!(
            files
                .iter()
                .find(|file| file.file == item.file)
                .unwrap()
                .idle
        );
    }
    assert!(
        setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::ClaudeMd)
            .unwrap()
            .items
            .iter()
            .all(|item| off(item).is_none())
    );
}

#[test]
fn exclusions_match_link_targets_and_brace_alternatives() {
    let fx = Fixture::new();
    project(&fx);
    let target = fx.home("shared/a.md", "# Shared");
    fx.link(&target, "work/app/.claude/rules/linked.md");
    fx.home("work/app/.claude/settings.json", &serde_json::json!({"claudeMdExcludes":[format!("{}/shared/{{a,b}}.md",fx.roots.home.display())]}).to_string());
    let items = memories(&scan(&fx.roots));
    assert_eq!(
        off(items.iter().find(|item| item.name == "linked.md").unwrap()),
        Some(MemoryOff::Excluded)
    );
}

#[test]
fn custom_memory_directory_keeps_disabled_files_visible() {
    let fx = Fixture::new();
    project(&fx);
    fx.home("custom/MEMORY.md", "# Saved");
    fx.home(
        ".claude/settings.json",
        r#"{"autoMemoryDirectory":"~/custom","autoMemoryEnabled":false}"#,
    );
    let scan = scan(&fx.roots);
    let items = memories(&scan);
    let memory = items.iter().find(|item| item.name == "MEMORY.md").unwrap();
    assert_eq!(off(memory), Some(MemoryOff::Disabled));
    assert!(
        scan.report().tools[0].setups[0].projects[0]
            .files
            .iter()
            .find(|file| file.file == memory.file)
            .unwrap()
            .idle
    );
}

#[test]
fn restricted_reads_disable_repository_chosen_memory_directory() {
    let fx = Fixture::new();
    project(&fx);
    fx.home("work/app/notes/MEMORY.md", "# Saved");
    fx.home("work/app/.claude/settings.json", &serde_json::json!({"autoMemoryDirectory":fx.path("work/app/notes"),"permissions":{"blockReadsOutsideWorkingDirectories":true}}).to_string());
    let items = memories(&scan(&fx.roots));
    assert_eq!(
        off(items.iter().find(|item| item.name == "MEMORY.md").unwrap()),
        Some(MemoryOff::RestrictedDirectory)
    );
}

#[test]
fn file_environment_can_disable_auto_memory_despite_the_enabled_setting() {
    let fx = Fixture::new();
    project(&fx);
    fx.home("custom/MEMORY.md", "# Saved");
    fx.home(
        ".claude/settings.json",
        r#"{"autoMemoryDirectory":"~/custom","autoMemoryEnabled":true,"env":{"CLAUDE_CODE_DISABLE_AUTO_MEMORY":"1"}}"#,
    );
    let items = memories(&scan(&fx.roots));
    assert_eq!(
        off(items.iter().find(|item| item.name == "MEMORY.md").unwrap()),
        Some(MemoryOff::Disabled)
    );
}

#[test]
fn an_inactive_personal_import_and_a_live_project_import_have_one_navigation_target() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/CLAUDE.md", "@~/work/app/shared.md");
    fx.home("work/app/CLAUDE.md", "@shared.md");
    fx.home("work/app/shared.md", "# Rules");
    fx.home(
        "work/app/.claude/settings.json",
        &serde_json::json!({"claudeMdExcludes":[fx.path(".claude/CLAUDE.md")]}).to_string(),
    );
    let s = scan(&fx.roots);
    let items = memories(&s);
    let shared: Vec<_> = items.iter().filter(|i| i.name == "shared.md").collect();
    assert_eq!(shared.len(), 1);
    assert_eq!(off(shared[0]), None);
    for parent in items.iter().filter(|i| i.name == "CLAUDE.md") {
        let view = s.read_file(&parent.file).unwrap();
        assert_eq!(view.marks[0].item.as_ref(), Some(&shared[0].id));
        assert_eq!(parent.uses()[0].item.as_ref(), Some(&shared[0].id));
    }
}

#[test]
fn registered_versions_choose_supported_builtin_ids_and_keep_explicit_imports() {
    for (version, id, active) in [
        ("2.1.276", "agents-md@builtin", false),
        ("2.1.277", "agents-md@builtin", true),
        ("2.1.284", "cc-plugin-agents-md@builtin", false),
        ("2.1.285", "agents-md@builtin", true),
        ("2.1.285", "cc-plugin-agents-md@builtin", true),
    ] {
        let f = Fixture::new();
        project(&f);
        let binary = f.home(
            &format!(".local/share/claude/versions/{version}"),
            "fixture",
        );
        f.link(&binary, ".local/bin/claude");
        f.home(".claude/settings.json", &serde_json::json!({"pluginConfigs":{id:{"options":{"instructionFiles":"claude-md-and-agents-md"}}}}).to_string());
        f.home("work/app/CLAUDE.md", "# Rules");
        f.home("work/app/AGENTS.md", "# Agents");
        let items = memories(&scan(&f.roots));
        let state = off(items.iter().find(|i| i.name == "AGENTS.md").unwrap());
        assert_eq!(state.is_none(), active, "{version} {id}");
        if version == "2.1.276" {
            assert_eq!(state, Some(MemoryOff::UnsupportedVersion));
        }
        f.home("work/app/CLAUDE.md", "@AGENTS.md");
        let imported = memories(&scan(&f.roots));
        assert_eq!(imported.len(), 2);
        assert!(imported.iter().all(|item| off(item).is_none()));
    }
}

#[cfg(unix)]
#[test]
fn skipping_one_link_does_not_disable_a_direct_import_in_the_same_file() {
    for text in ["@skip.md\n@shared.md", "@shared.md\n@skip.md"] {
        let fx = Fixture::new();
        project(&fx);
        fx.home("work/app/CLAUDE.md", text);
        fx.home("work/app/shared.md", "# shared");
        std::os::unix::fs::symlink("shared.md", fx.path("work/app/skip.md")).unwrap();
        fx.home(
            "work/app/.claude/settings.json",
            r#"{"claudeMdExcludes":["**/skip.md"]}"#,
        );
        let listed = memories(&scan(&fx.roots));
        assert_eq!(listed.len(), 2);
        let shared = &listed[1];
        assert_eq!(shared.name, "shared.md");
        assert_eq!(off(shared), None);
        let Detail::Memory(parent) = &listed[0].detail else {
            panic!()
        };
        assert_eq!(parent.uses.len(), 2);
        assert!(
            parent
                .uses
                .iter()
                .all(|usage| usage.item.as_ref() == Some(&shared.id))
        );
    }
}

#[test]
fn a_personal_link_and_project_path_share_instruction_identity_across_pages() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/CLAUDE.md", "@alias.md");
    fx.home("work/app/CLAUDE.md", "@shared.md");
    let target = fx.home("work/app/shared.md", "# Shared");
    fx.link(&target, ".claude/alias.md");
    fx.home(
        "work/app/.claude/settings.json",
        &serde_json::json!({
            "claudeMdExcludes":[fx.path(".claude/CLAUDE.md")]
        })
        .to_string(),
    );
    let data = scan(&fx.roots);
    let listed = memories(&data);
    let shared = listed.iter().find(|i| i.name == "shared.md").unwrap();
    assert!(off(shared).is_none());
    assert!(!listed.iter().any(|i| i.name == "alias.md"));
    for parent in listed.iter().filter(|item| item.name == "CLAUDE.md") {
        assert_eq!(parent.uses()[0].item.as_ref(), Some(&shared.id));
        assert_eq!(
            data.read_file(&parent.file).unwrap().marks[0].item.as_ref(),
            Some(&shared.id)
        );
    }
}

#[test]
fn managed_only_keeps_path_rules_and_their_imports_on_demand() {
    let f = Fixture::new();
    project(&f);
    f.home(".claude/settings.json",r#"{"pluginConfigs":{"cc-plugin-agents-md@builtin":{"options":{"instructionFiles":"managed-only"}}},"claudeMdExcludes":["**/excluded.md"]}"#);
    f.home("work/app/.claude/rules/early.md", "# Rule");
    f.home(
        "work/app/.claude/rules/all.md",
        "---\npaths: [\"**\"]\n---\n# All",
    );
    f.home(
        "work/app/.claude/rules/match.md",
        "---\npaths: [\"src/**\"]\n---\n@../../shared.md\n",
    );
    f.home(
        "work/app/.claude/rules/excluded.md",
        "---\npaths: [\"src/**\"]\n---\n",
    );
    f.home("work/app/shared.md", "import");
    let data = scan(&f.roots);
    let setup = &data.report().tools[0].setups[0];
    let page =
        layerglass_core::rules::project_configuration(data.report(), setup, &setup.projects[0]);
    let instructions = page
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap();
    let order = layerglass_core::rules::read_order(instructions);
    let item = |name: &str| instructions.items.iter().find(|i| i.name == name).unwrap();
    assert_eq!(
        order.later,
        [item("match.md").id.clone(), item("shared.md").id.clone()]
    );
    assert!(order.now.is_empty());
    assert_eq!(off(item("early.md")), Some(MemoryOff::InstructionMode));
    assert_eq!(off(item("all.md")), Some(MemoryOff::InstructionMode));
    assert_eq!(off(item("excluded.md")), Some(MemoryOff::Excluded));
}

#[test]
fn a_startup_import_wins_over_an_earlier_path_scoped_rule_for_the_whole_chain() {
    let f = Fixture::new();
    project(&f);
    f.home(
        ".claude/rules/later.md",
        "---\npaths: [\"src/**\"]\n---\n@~/work/app/shared.md",
    );
    f.home("work/app/CLAUDE.md", "@shared.md");
    f.home("work/app/shared.md", "@leaf.md");
    f.home("work/app/leaf.md", "import");
    let data = scan(&f.roots);
    let setup = &data.report().tools[0].setups[0];
    let page =
        layerglass_core::rules::project_configuration(data.report(), setup, &setup.projects[0]);
    let instructions = page
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap();
    let order = layerglass_core::rules::read_order(instructions);
    let item = |name: &str| instructions.items.iter().find(|i| i.name == name).unwrap();
    assert_eq!(order.later, [item("later.md").id.clone()]);
    assert_eq!(
        order.now.iter().map(|s| &s.item).collect::<Vec<_>>(),
        [
            &item("CLAUDE.md").id,
            &item("shared.md").id,
            &item("leaf.md").id
        ]
    );
    assert_eq!(
        item("later.md").uses()[0].item.as_ref(),
        Some(&item("shared.md").id)
    );
    let global = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap();
    assert_eq!(layerglass_core::rules::read_order(global).later.len(), 3);
}

#[test]
fn a_short_on_demand_path_survives_a_longer_startup_path_at_the_import_limit() {
    let f = Fixture::new();
    project(&f);
    f.home(
        ".claude/rules/later.md",
        "---\npaths: [\"src/**\"]\n---\n@~/work/app/shared.md",
    );
    for (source, target) in [
        ("CLAUDE", "a"),
        ("a", "b"),
        ("b", "c"),
        ("c", "shared"),
        ("shared", "leaf"),
    ] {
        f.home(&format!("work/app/{source}.md"), &format!("@{target}.md"));
    }
    f.home("work/app/leaf.md", "import");
    let data = scan(&f.roots);
    let setup = &data.report().tools[0].setups[0];
    let page =
        layerglass_core::rules::project_configuration(data.report(), setup, &setup.projects[0]);
    let instructions = page
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap();
    let order = layerglass_core::rules::read_order(instructions);
    let item = |name: &str| instructions.items.iter().find(|i| i.name == name).unwrap();
    assert!(
        order
            .now
            .iter()
            .any(|slot| slot.item == item("shared.md").id)
    );
    assert_eq!(
        order.later,
        [item("later.md").id.clone(), item("leaf.md").id.clone()]
    );
}

#[test]
fn project_imports_outside_the_working_directory_need_separate_approval() {
    let fx = Fixture::new();
    fx.home(".claude/CLAUDE.md", "@~/personal.md\n");
    fx.home("personal.md", "user");
    fx.home("work/app/CLAUDE.md", "@../external.md\n@inside.md\n");
    fx.home("work/app/inside.md", "inside");
    fx.home("work/external.md", "@leaf.md\n");
    fx.home("work/leaf.md", "leaf");
    fx.home("work/.claude/rules/ancestor.md", "ancestor");
    #[cfg(unix)]
    {
        let shared = fx.home("unconditional.md", "shared");
        let scoped = fx.home("scoped.md", "---\npaths: [\"src/**\"]\n---\nscoped");
        fx.link(&shared, "work/app/.claude/rules/shared.md");
        fx.link(&scoped, "work/app/.claude/rules/conditional.md");
    }
    for approved in [None, Some(false), Some(true)] {
        let mut facts =
            serde_json::json!({"hasTrustDialogAccepted":true,"lastSessionId":"example"});
        if let Some(value) = approved {
            facts["hasClaudeMdExternalIncludesApproved"] = value.into();
        }
        fx.home(
            ".claude.json",
            &serde_json::json!({"projects":{fx.path("work/app").to_str().unwrap():facts}})
                .to_string(),
        );
        let data = scan(&fx.roots);
        let entries = memories(&data);
        let reason = |name: &str| {
            off(entries
                .iter()
                .find(|item| item.name == name)
                .unwrap_or_else(|| panic!("missing {name}")))
        };
        for name in ["inside.md", "personal.md", "ancestor.md"] {
            assert_eq!(reason(name), None, "{name} {approved:?}");
        }
        for name in ["external.md", "leaf.md"] {
            assert_eq!(
                reason(name).is_none(),
                approved == Some(true),
                "{name} {approved:?}"
            );
        }
        #[cfg(unix)]
        {
            assert_eq!(
                reason("shared.md").is_none(),
                approved == Some(true),
                "{approved:?}"
            );
            assert!(reason("conditional.md").is_some());
        }
    }
}

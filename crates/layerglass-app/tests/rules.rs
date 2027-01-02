//! Reads the latest scan through the app API to check the project list, effective kinds, files,
//! merged settings, grouped search results, and the catalog of kind descriptions.

mod test_mac;

use layerglass_app::{
    LayerglassError, field_sentence, hook_events, keybinding_action, keybinding_context, kind_info,
    read_query, setting_sentence, setting_topics, tool_name,
};
use layerglass_core::model::{ConfigDomain, FieldOwner, Found, KindId, Language, MergeHow, ToolId};
use test_mac::Mac;

/// Registers ~/work/app as a previously used, trusted project in the temporary configuration. The
/// project overrides the model in local settings and supplies its own CLAUDE.md.
fn mac_with_a_project() -> Mac {
    let mac = Mac::new();
    mac.home(
        ".claude/settings.json",
        r#"{ "model": "opus", "permissions": { "allow": ["Read"] } }"#,
    );
    mac.home(
        "work/app/.claude/settings.local.json",
        r#"{ "model": "sonnet" }"#,
    );
    mac.home("work/app/CLAUDE.md", "# App\n");
    mac.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "s" }} }} }}"#,
            mac.path("work/app").display()
        ),
    );
    mac
}

#[test]
fn a_project_page_answers_from_the_last_read() {
    let mac = mac_with_a_project();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let rows = snapshot.project_rows(Vec::new());
    assert_eq!(rows.len(), 1);
    let project = rows[0].id.clone();
    assert_eq!(rows[0].name, "app");
    let view = snapshot
        .project_view(ToolId::ClaudeCode, project, Vec::new())
        .expect("project");
    assert!(
        view.configuration
            .kinds
            .iter()
            .any(|kind| kind.id == KindId::Settings)
    );
    let settings = view.configuration.settings.expect("settings");
    let model = settings
        .merged
        .iter()
        .find(|key| key.key == "model")
        .expect("model");
    assert_eq!(
        (model.how, model.value.as_ref().unwrap().text.as_str()),
        (MergeHow::Wins, "sonnet")
    );
    assert!(!view.configuration.files.is_empty());
    assert!(matches!(
        snapshot.project_view(ToolId::ClaudeCode, "nope".to_owned(), Vec::new()),
        Err(LayerglassError::UnknownProject { project }) if project == "nope"
    ));
}

#[test]
fn search_goes_from_typing_to_groups() {
    let mac = mac_with_a_project();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let query = read_query("model".to_owned());
    let setups = snapshot.file_search_setups(query.clone(), Vec::new());
    let hits = snapshot.search_text(setups, query.file_words.clone());
    let groups = snapshot.search(query, hits, None, Language::En, Vec::new());
    let best = &groups[0].results[0];
    assert_eq!((best.found, best.title.as_str()), (Found::Item, "model"));
}

#[test]
fn the_kind_table_and_key_sentences_answer_in_both_languages() {
    let info = kind_info(ToolId::ClaudeCode, KindId::Subagents).expect("subagents");
    assert_eq!(
        (info.name.en.as_str(), info.name.zh.as_str()),
        ("Subagents", "子代理")
    );
    assert_eq!(tool_name(ToolId::Codex), "Codex");
    let model = setting_sentence(ToolId::ClaudeCode, ConfigDomain::Config, "model".to_owned())
        .expect("documented");
    assert!(!model.en.is_empty() && !model.zh.is_empty());
    assert!(setting_sentence(ToolId::Codex, ConfigDomain::Config, "model".to_owned()).is_some());
    assert!(
        setting_sentence(
            ToolId::ClaudeCode,
            ConfigDomain::Config,
            "notAKey".to_owned()
        )
        .is_none()
    );
}

#[test]
fn topics_keybindings_fields_and_hook_events_answer_in_both_languages() {
    let topic = &setting_topics(ToolId::ClaudeCode)[0];
    assert_eq!(topic.id, "model-and-responses");
    assert!(!topic.name.zh.is_empty() && topic.name.zh != topic.name.en);
    assert_eq!(setting_topics(ToolId::Codex)[0].id, "models");
    assert!(keybinding_context("Chat".to_owned()).is_some());
    assert!(keybinding_action("chat:submit".to_owned()).is_some());
    assert!(
        field_sentence(
            ToolId::ClaudeCode,
            FieldOwner::Skill,
            "description".to_owned()
        )
        .is_some()
    );
    assert!(field_sentence(ToolId::Codex, FieldOwner::Skill, "description".to_owned()).is_none());
    assert_eq!(hook_events(ToolId::ClaudeCode)[0].name, "SessionStart");
    assert_eq!(hook_events(ToolId::Codex)[0].name, "SessionStart");
}

#[test]
fn an_old_snapshot_keeps_project_rules_and_search_together_after_a_refresh() {
    let mac = mac_with_a_project();
    let core = mac.core();
    let old = core.scan().unwrap();
    let project = old.project_rows(Vec::new())[0].id.clone();
    let before = old
        .project_view(ToolId::ClaudeCode, project.clone(), Vec::new())
        .expect("settings")
        .configuration
        .settings
        .expect("settings tab");
    let query = read_query("sonnet".to_owned());
    let setups = old.file_search_setups(query.clone(), Vec::new());
    let hits = old.search_text(setups, query.file_words.clone());

    mac.home(
        "work/app/.claude/settings.local.json",
        r#"{"model":"haiku"}"#,
    );
    let current = core.scan().unwrap();
    let still_before = old
        .project_view(ToolId::ClaudeCode, project.clone(), Vec::new())
        .expect("old settings")
        .configuration
        .settings
        .expect("settings tab");
    let now = current
        .project_view(ToolId::ClaudeCode, project, Vec::new())
        .expect("new settings")
        .configuration
        .settings
        .expect("settings tab");
    let model = |settings: &layerglass_core::model::ProjectSettings| {
        settings
            .merged
            .iter()
            .find(|key| key.key == "model")
            .expect("model")
            .value
            .as_ref()
            .unwrap()
            .text
            .clone()
    };
    assert_eq!(model(&before), "sonnet");
    assert_eq!(model(&still_before), "sonnet");
    assert_eq!(model(&now), "haiku");
    let groups = old.search(query, hits, None, Language::En, Vec::new());
    assert!(
        groups
            .iter()
            .flat_map(|group| &group.results)
            .any(|result| result.found == Found::Line && result.title.contains("sonnet"))
    );
}

#[test]
fn a_cancelled_palette_search_stops_entries_text_and_ranking_without_affecting_the_next_query() {
    use layerglass_app::FileSearch;
    use layerglass_core::search::search_until;
    use std::cell::Cell;

    let mac = mac_with_a_project();
    let snapshot = mac.core().scan().unwrap();
    let query = read_query("model".to_owned());
    let cancelled = FileSearch::new();
    cancelled.cancel();
    assert!(
        cancelled
            .run(snapshot.clone(), query.clone(), Vec::new())
            .hits
            .is_empty()
    );
    assert!(
        cancelled
            .rank(
                snapshot.clone(),
                query.clone(),
                Vec::new(),
                None,
                Language::En,
                Vec::new()
            )
            .is_empty()
    );
    let next = FileSearch::new();
    let hits = next.run(snapshot.clone(), query.clone(), Vec::new()).hits;
    assert!(!hits.is_empty());
    let report = snapshot.report();
    for hits in [Vec::new(), hits] {
        let expected = snapshot.search(query.clone(), hits.clone(), None, Language::En, Vec::new());
        assert!(!expected.is_empty());
        assert_eq!(
            next.rank(
                snapshot.clone(),
                query.clone(),
                hits.clone(),
                None,
                Language::En,
                Vec::new()
            ),
            expected
        );
        let checks = Cell::new(0);
        let count = || {
            checks.set(checks.get() + 1);
            false
        };
        assert_eq!(
            search_until(&report, &[], &query, &hits, None, Language::En, &count),
            expected
        );
        let full = checks.get();
        for limit in [full / 4, full / 2, full * 3 / 4] {
            checks.set(0);
            let stop = || {
                checks.set(checks.get() + 1);
                checks.get() >= limit
            };
            assert!(
                search_until(&report, &[], &query, &hits, None, Language::En, &stop).is_empty()
            );
            assert!(checks.get() < full);
        }
    }
}

#[test]
fn file_search_reserves_results_for_navigable_projects_even_when_filtered_by_tool() {
    let mac = mac_with_a_project();
    mac.home("work/app/AGENTS.md", "visible navneedle");
    mac.home("only-trusted/AGENTS.md", "trusted navneedle");
    mac.home(
        ".codex/config.toml",
        &format!(
            "[projects.{:?}]\ntrust_level='trusted'\n[projects.{:?}]\ntrust_level='trusted'\n",
            mac.path("only-trusted"),
            mac.path("work/app")
        ),
    );
    let snapshot = mac.core().scan().unwrap();
    let query = read_query("codex navneedle".to_owned());
    let hits = layerglass_app::FileSearch::new()
        .run(snapshot, query, vec![])
        .hits;
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|hit| hit.text == "visible navneedle"));
    assert!(hits.iter().any(|hit| hit.text == "trusted navneedle"));
}

#[test]
fn search_scopes_names_and_masked_lines_before_ranking() {
    let mac = mac_with_a_project();
    mac.home(".claude/CLAUDE.md", "base scopeword");
    mac.home("work/app/CLAUDE.md", "project scopeword");
    mac.home(".codex/AGENTS.md", "other scopeword");
    let snapshot = mac.core().scan().unwrap();
    let project = snapshot.project_rows(vec![])[0].id.clone();
    let check = |scope: &layerglass_app::FileSearch, expected: usize, target: Option<&str>| {
        let query = read_query("scopeword".into());
        let hits = scope.run(snapshot.clone(), query.clone(), vec![]).hits;
        assert_eq!(hits.len(), expected);
        assert!(hits.iter().all(|hit| !hit.text.contains("other")));
        for (query, hits) in [(query, hits), (read_query("CLAUDE.md".into()), vec![])] {
            let groups = scope.rank(snapshot.clone(), query, hits, None, Language::En, vec![]);
            let rows: Vec<_> = groups.iter().flat_map(|g| &g.results).collect();
            assert_eq!(rows.is_empty(), expected == 0);
            assert!(
                rows.iter()
                    .all(|row| row.tool == ToolId::ClaudeCode && row.project.as_deref() == target)
            );
        }
    };
    let local = layerglass_app::FileSearch::scoped(ToolId::ClaudeCode, None);
    check(&local, 1, None);
    check(
        &layerglass_app::FileSearch::scoped(ToolId::ClaudeCode, Some(project.clone())),
        2,
        Some(&project),
    );
    check(
        &layerglass_app::FileSearch::scoped(ToolId::ClaudeCode, Some("expired".into())),
        0,
        None,
    );
    assert!(
        local
            .run(
                snapshot.clone(),
                read_query("codex scopeword".into()),
                vec![]
            )
            .hits
            .is_empty()
    );
    assert_eq!(
        layerglass_app::FileSearch::new()
            .run(snapshot, read_query("scopeword".into()), vec![])
            .hits
            .len(),
        3
    );
}

#[test]
fn setup_view_resolves_missing_preferences_and_delivers_the_same_scope_for_every_consumer() {
    use layerglass_core::model::{KindId, ShownSetup, SkillAccess};
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{");
    mac.home(".claude/CLAUDE.md", "personal");
    mac.home(
        ".claude/skills/private/SKILL.md",
        "---\nname: private\ndescription: Test\nuser-invocable: false\n---\n",
    );
    let snapshot = mac.core().scan().unwrap();
    let report = snapshot.report();
    let view = snapshot.setup_view(vec![ShownSetup {
        tool: ToolId::ClaudeCode,
        setup: "removed".into(),
    }]);
    let scope = view
        .scopes
        .iter()
        .find(|s| s.tool == ToolId::ClaudeCode)
        .unwrap();
    let setup = &report.tools[0].setups[0];
    assert_eq!(scope.setup, setup.id);
    assert!(scope.facts.incomplete.contains(&KindId::CodeIntelligence));
    assert_eq!(
        scope.facts.skills.values().copied().collect::<Vec<_>>(),
        [SkillAccess::Automatic]
    );
    let kind = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap();
    assert_eq!(scope.facts.order, layerglass_core::rules::read_order(kind));
    assert_eq!(
        view.relations,
        layerglass_core::rules::setup_relations(&report, &[])
    );
}

#[test]
fn a_project_only_listed_by_another_tool_does_not_grant_local_search() {
    let mac = mac_with_a_project();
    mac.home(".codex/config.toml", "model = 'uniqueprojectneedle'");
    let snapshot = mac.core().scan().unwrap();
    let project = snapshot.project_rows(vec![])[0].id.clone();
    let scope = layerglass_app::FileSearch::scoped(ToolId::Codex, Some(project));
    assert!(
        scope
            .run(
                snapshot.clone(),
                read_query("uniqueprojectneedle".into()),
                vec![]
            )
            .hits
            .is_empty()
    );
    assert!(
        scope
            .rank(
                snapshot,
                read_query("model".into()),
                vec![],
                None,
                Language::En,
                vec![]
            )
            .is_empty()
    );
}

#[test]
fn delayed_body_results_reuse_the_same_name_groups_and_honor_cancellation() {
    let mac = mac_with_a_project();
    let snapshot = mac.core().scan().unwrap();
    let query = read_query("model".into());
    let op = layerglass_app::FileSearch::scoped(ToolId::ClaudeCode, None);
    let search = op
        .clone()
        .prepare(snapshot.clone(), query.clone(), None, Language::En, vec![])
        .unwrap();
    let expected = |hits| {
        serde_json::to_value(op.rank(
            snapshot.clone(),
            query.clone(),
            hits,
            None,
            Language::En,
            vec![],
        ))
        .unwrap()
    };
    assert_eq!(
        serde_json::to_value(search.names()).unwrap(),
        expected(vec![])
    );
    let hits = op.run(snapshot.clone(), query.clone(), vec![]).hits;
    assert!(!hits.is_empty());
    assert_eq!(
        serde_json::to_value(search.complete().groups).unwrap(),
        expected(hits)
    );
    op.cancel();
    assert!(search.names().is_empty());
    assert!(search.complete().groups.is_empty());
}

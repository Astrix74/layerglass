//! Configuration diagnostics identify causes from isolated configurations, sources, and effective
//! values. All commands and addresses under test are synthetic.

use std::sync::Arc;

use crate::fixtures::Fixture;
use layerglass_core::model::{
    ConfigurationDiagnostic, DefinitionShape, DiagnosticReason, DiagnosticState, Expected,
    FileOrigin, KindId, ReferenceProblem, ShownSetup, ToolId,
};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan, rules, scan, scan_with_preferences,
};
use serde_json::json;

fn setup(scan: &Scan, tool: ToolId) -> Vec<ConfigurationDiagnostic> {
    rules::setup_diagnostics(scan.report(), &[])
        .into_iter()
        .find(|configuration| configuration.tool == tool)
        .unwrap()
        .diagnostics
}

fn named_file<'a>(scan: &'a Scan, diagnostic: &ConfigurationDiagnostic) -> &'a str {
    &scan
        .report()
        .files
        .iter()
        .find(|file| file.id == diagnostic.source.file)
        .unwrap()
        .path
}

#[test]
fn syntax_error_owns_settings_even_when_there_are_zero_rows_and_other_categories_rely_on_it() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{\n  \"model\": }");
    let broken = scan(&f.roots);
    let issues = setup(&broken, ToolId::ClaudeCode);
    let [issue] = issues.as_slice() else {
        panic!("{issues:?}")
    };
    assert_eq!(
        (issue.kind, issue.state),
        (KindId::Settings, DiagnosticState::Problem)
    );
    for dependent in [
        KindId::Hooks,
        KindId::Plugins,
        KindId::CodeIntelligence,
        KindId::Skills,
        KindId::Mcp,
        KindId::ClaudeMd,
    ] {
        assert!(
            issue.affected.contains(&dependent),
            "{dependent:?} {issue:?}"
        );
    }
    assert!(!issue.affected.contains(&KindId::CodexPlugins));
    assert!(
        matches!(issue.reason, DiagnosticReason::Syntax { error } if error.line == 2 && error.column > 1)
    );
    assert_eq!(named_file(&broken, issue), "~/.claude/settings.json");
    f.home(".claude/settings.json", "{}");
    assert!(setup(&scan(&f.roots), ToolId::ClaudeCode).is_empty());
}

#[test]
fn broken_activation_inputs_affect_only_their_own_consumers() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(".claude/plugins/installed_plugins.json", "{");
    f.home(".claude/keybindings.json", "{");
    f.home(".codex/config.toml", "bad = [");
    f.home(".codex/optional.config.toml", "bad = [");
    let current = scan(&f.roots);
    let claude = setup(&current, ToolId::ClaudeCode);
    let registry = claude
        .iter()
        .find(|d| named_file(&current, d).ends_with("installed_plugins.json"))
        .unwrap();
    assert!(registry.affected.contains(&KindId::CodeIntelligence));
    assert!(!registry.affected.contains(&KindId::ClaudeMd));
    let keys = claude
        .iter()
        .find(|d| named_file(&current, d).ends_with("keybindings.json"))
        .unwrap();
    assert!(!keys.affected.contains(&KindId::Plugins));
    let codex = setup(&current, ToolId::Codex);
    let active = codex
        .iter()
        .find(|d| named_file(&current, d).ends_with("/config.toml"))
        .unwrap();
    assert!(active.affected.contains(&KindId::CodexPlugins));
    assert!(active.affected.contains(&KindId::CodexSkills));
    assert!(!active.affected.contains(&KindId::CodeIntelligence));
    let profile = codex
        .iter()
        .find(|d| named_file(&current, d).ends_with("optional.config.toml"))
        .unwrap();
    assert!(profile.affected.is_empty());
}

#[test]
fn claude_hook_groups_still_require_a_handler_list() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"hooks":{"Stop":[{"matcher":"any"}]}}"#,
    );
    let scanned = scan(&f.roots);
    let issues = setup(&scanned, ToolId::ClaudeCode);
    assert!(
        issues.iter().any(|issue| issue.kind == KindId::Hooks
            && matches!(&issue.reason,
                DiagnosticReason::RequiredFields{fields} if fields == &["hooks"]
            )),
        "{issues:?}"
    );
}

#[test]
fn hooks_keep_required_field_locations_and_do_not_count_unsupported_or_disabled_handlers() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        &json!({"hooks":{"Stop":[{"hooks":[
        {"command":"echo missing-type"},
        {"type":"command","command":false},
        {"type":"http","url":false},
        {"type":"mcp_tool"},
        {"type":"prompt"},
        {"type":"agent","prompt":0},
        {"type":"future"},
        {"type":"command","command":"echo works"}
    ]}],"SessionStart":false}})
        .to_string(),
    );
    let report = scan(&f.roots);
    let issues = setup(&report, ToolId::ClaudeCode);
    let fields: Vec<_> = issues
        .iter()
        .filter_map(|issue| match &issue.reason {
            DiagnosticReason::RequiredFields { fields } => {
                assert_eq!(issue.state, DiagnosticState::Problem);
                assert!(issue.source.lines.is_some());
                Some(fields.iter().map(String::as_str).collect::<Vec<_>>())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        fields,
        [
            ["type"].as_slice(),
            &["command"],
            &["url"],
            &["server", "tool"],
            &["prompt"],
            &["prompt"]
        ]
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.reason == DiagnosticReason::UnknownType
                && issue.state == DiagnosticState::Unknown)
    );
    assert!(issues.iter().any(|issue| issue.reason
        == DiagnosticReason::Structure {
            expected: DefinitionShape::List
        }
        && issue.source.item.is_none()));
    f.home(".codex/config.toml", "[features]\nhooks = false");
    f.home(".codex/hooks.json", r#"{"hooks":{"Stop":[{"hooks":[{"type":"command"},{"type":"prompt","prompt":"fixture"},{"type":"agent","prompt":"fixture"}]}]}}"#);
    let report = scan(&f.roots);
    let codex = setup(&report, ToolId::Codex);
    assert_eq!(
        codex
            .iter()
            .filter(|issue| issue.reason == DiagnosticReason::SkippedHook)
            .count(),
        2
    );
    assert!(
        codex
            .iter()
            .all(|issue| issue.state == DiagnosticState::Inactive),
        "{codex:?}"
    );
}

#[test]
fn script_diagnoses_only_necessary_paths_and_imports_point_to_the_declaration() {
    let f = Fixture::new();
    let target = f.path("tools/build.py");
    let link = f.link(&f.path("tools/not-installed.py"), "tools/linked.py");
    let looped = f.link(&f.path("tools/cycle.py"), "tools/cycle.py");
    let directory = f.path("tools");
    let path = |program: &str, file: &std::path::Path| format!("{program} '{}'", file.display());
    let settings = json!({"hooks":{"PreToolUse":[{"hooks":[
        {"type":"command","command":path("python3", &target)},
        {"type":"command","command":path("node", &link)},
        {"type":"command","command":path("bash", &looped)},
        {"type":"command","command":path("sh", &directory)},
        {"type":"command","command":"python3 /Network/fixture/private.py"},
        {"type":"command","command":format!("echo '{}'", target.display())},
        {"type":"command","command":format!("false && {}", path("python3", &target))},
        {"type":"command","command":"python3 \"$RUNTIME_SCRIPT\""},
        {"type":"command","command":"echo works"}
    ]}]}});
    f.home(
        ".claude/settings.json",
        &serde_json::to_string_pretty(&settings).unwrap(),
    );
    f.home(
        ".claude/CLAUDE.md",
        "Guide\n@./missing.md\n[optional](./missing.md)\n",
    );
    f.home(".codex/AGENTS.md", "Guide\n@./missing.md\n");
    let broken = scan(&f.roots);
    let issues = setup(&broken, ToolId::ClaudeCode);
    let references: Vec<_> = issues
        .iter()
        .filter(|issue| issue.kind == KindId::Hooks)
        .map(|issue| (issue.reason.clone(), issue.state))
        .collect();
    let known = |problem| {
        (
            DiagnosticReason::Reference { problem },
            DiagnosticState::Problem,
        )
    };
    assert_eq!(
        references,
        [
            known(ReferenceProblem::Missing),
            known(ReferenceProblem::BrokenLink),
            known(ReferenceProblem::BrokenLink),
            known(ReferenceProblem::WrongType),
            (
                DiagnosticReason::Reference {
                    problem: ReferenceProblem::Network
                },
                DiagnosticState::Unknown
            ),
            (
                DiagnosticReason::Reference {
                    problem: ReferenceProblem::Unavailable
                },
                DiagnosticState::Unknown
            )
        ]
    );
    let import = issues
        .iter()
        .find(|issue| issue.kind == KindId::ClaudeMd)
        .unwrap();
    assert_eq!(
        import.reason,
        DiagnosticReason::Reference {
            problem: ReferenceProblem::Missing
        }
    );
    assert_eq!(import.source.lines.unwrap().from, 2);
    assert_eq!(import.target.as_deref(), Some("@./missing.md"));
    assert_eq!(named_file(&broken, import), "~/.claude/CLAUDE.md");
    assert!(setup(&broken, ToolId::Codex).is_empty());
    let missing_id = issues
        .iter()
        .find(|issue| issue.kind == KindId::Hooks)
        .unwrap()
        .id
        .clone();
    f.home("tools/build.py", "print('fixture')\n");
    f.home(".claude/missing.md", "Imported\n");
    let repaired = setup(&scan(&f.roots), ToolId::ClaudeCode);
    assert!(
        !repaired
            .iter()
            .any(|issue| issue.id == missing_id || issue.kind == KindId::ClaudeMd)
    );
}

#[test]
fn an_unchecked_file_in_a_command_leaves_the_number_of_servers_known() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        &json!({"mcpServers": {"notes": {"command": "node", "args": ["~/mcp/notes.mjs"]}}})
            .to_string(),
    );
    f.home(".claude/CLAUDE.md", "Guide\n@/net/host/more.md\n");
    let data = scan(&f.roots);
    let current = rules::setup_diagnostics(data.report(), &[])
        .into_iter()
        .find(|configuration| configuration.tool == ToolId::ClaudeCode)
        .unwrap();
    let unknown: Vec<_> = current
        .diagnostics
        .iter()
        .filter(|issue| issue.state == DiagnosticState::Unknown)
        .map(|issue| issue.kind)
        .collect();
    assert_eq!(unknown, [KindId::ClaudeMd, KindId::Mcp]);
    // An import we can't inspect may bring in other instruction files, so the total for that kind
    // remains uncertain.
    assert_eq!(current.facts.incomplete, [KindId::ClaudeMd]);
}

#[test]
fn a_malformed_project_only_mcp_keeps_its_diagnostic_even_without_any_valid_servers() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.'{}']\ntrust_level='trusted'",
            f.path("project").display()
        ),
    );
    f.home("project/.codex/config.toml", "[mcp_servers]\nshape='bad'\n");
    let data = scan(&f.roots);
    let config = &data.report().tools[1].setups[0];
    let current = rules::project_configuration(data.report(), config, &config.projects[0]);
    let issue = current
        .diagnostics
        .iter()
        .find(|d| d.kind == KindId::CodexMcp)
        .unwrap();
    assert_eq!(issue.state, DiagnosticState::Problem);
    assert_eq!(issue.source.lines.unwrap().from, 2);
    assert_eq!(named_file(&data, issue), "~/project/.codex/config.toml");
    assert!(setup(&data, ToolId::Codex).is_empty());
}

#[test]
fn shared_file_errors_use_the_current_tools_instruction_category() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(
        ".claude.json",
        &json!({"projects": {f.path("app").to_str().unwrap(): {"lastSessionId":"test"}}})
            .to_string(),
    );
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.'{}']\ntrust_level='trusted'",
            f.path("app").display()
        ),
    );
    f.home("app/CLAUDE.md", "@AGENTS.md");
    f.home("app/AGENTS.md", "---\nname: [unterminated\n---\n");
    let data = scan(&f.roots);
    let config = &data.report().tools[0].setups[0];
    let current = rules::project_configuration(data.report(), config, &config.projects[0]);
    assert!(
        current
            .diagnostics
            .iter()
            .any(|d| d.kind == KindId::ClaudeMd && named_file(&data, d) == "~/app/AGENTS.md")
    );
}

#[test]
fn merged_codex_mcp_checks_two_transport_sources_and_allows_the_project_to_replace_a_scalar() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!(
        "[projects.\"{}\"]\ntrust_level='trusted'\n[mcp_servers]\nshape = 'bad'\n[mcp_servers.conflict]\ncommand = 'node'\n",
        f.path("project").display()));
    f.home("project/.codex/config.toml", "[mcp_servers.shape]\ncommand='node'\n[mcp_servers.conflict]\nurl='https://example.invalid'\n");
    let report = scan(&f.roots);
    let standalone = setup(&report, ToolId::Codex);
    let not_a_table = DiagnosticReason::RefusedValue {
        key: "shape".into(),
        place: None,
        expected: vec![Expected::Table],
    };
    let found = standalone
        .iter()
        .find(|issue| issue.kind == KindId::CodexMcp);
    assert_eq!(found.unwrap().reason, not_a_table);
    let configuration = report
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap();
    let setup = &configuration.setups[0];
    let project = &setup.projects[0];
    let result = rules::project_configuration(report.report(), setup, project);
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|issue| issue.reason == not_a_table)
    );
    let issue = result
        .diagnostics
        .iter()
        .find(|issue| issue.reason == DiagnosticReason::TransportConflict)
        .unwrap();
    assert_eq!(
        (issue.kind, issue.state),
        (KindId::CodexMcp, DiagnosticState::Problem)
    );
    assert_eq!(named_file(&report, issue), "~/project/.codex/config.toml");
    assert_eq!(issue.source.lines.unwrap().from, 4);
    let [other] = issue.related.as_slice() else {
        panic!("{issue:?}")
    };
    assert!(
        report
            .report()
            .files
            .iter()
            .any(|file| file.id == other.file && file.path == "~/.codex/config.toml")
    );
    assert_eq!(other.lines.unwrap().from, 6);
}

#[test]
fn claude_mcp_and_both_subagent_formats_distinguish_supported_definitions() {
    let f = Fixture::new();
    f.home(".claude.json", r#"{"mcpServers":{"missingType":{"url":"https://example.invalid"},"local":{"command":false},"remote":{"type":"sse","url":"https://example.invalid"},"invalidShape":true}}"#);
    f.home(
        ".claude/agents/invalid.md",
        "---\nname: '-invalid'\ndescription: Fixture\n---\n",
    );
    f.home(".claude/agents/missing.md", "---\nname: missing\n---\n");
    f.home(
        ".claude/agents/README.md",
        "# Instructions for maintainers\n",
    );
    f.home(".codex/agents/invalid.toml", "name = false\n");
    f.home(
        ".codex/agents/good.toml",
        "name = 'good'\ndescription = 'ok'\ndeveloper_instructions = 'Read'\n",
    );
    let report = scan(&f.roots);
    let claude = setup(&report, ToolId::ClaudeCode);
    let counted = |kind, reason| {
        claude
            .iter()
            .any(|issue| issue.kind == kind && issue.reason == reason)
    };
    assert!(counted(
        KindId::Mcp,
        DiagnosticReason::RequiredFields {
            fields: vec!["type".into()]
        }
    ));
    assert!(counted(
        KindId::Mcp,
        DiagnosticReason::RequiredFields {
            fields: vec!["command".into()]
        }
    ));
    assert!(counted(
        KindId::Mcp,
        DiagnosticReason::Structure {
            expected: DefinitionShape::Object
        }
    ));
    assert!(counted(KindId::Subagents, DiagnosticReason::AgentName));
    assert!(counted(
        KindId::Subagents,
        DiagnosticReason::RequiredFields {
            fields: vec!["description".into()]
        }
    ));
    assert_eq!(claude.len(), 5, "{claude:?}");
    let codex = setup(&report, ToolId::Codex);
    let [issue] = codex.as_slice() else {
        panic!("{codex:?}")
    };
    assert_eq!(issue.kind, KindId::CodexSubagents);
    assert_eq!(
        issue.reason,
        DiagnosticReason::RequiredFields {
            fields: vec![
                "name".into(),
                "description".into(),
                "developer_instructions".into()
            ]
        }
    );
}

#[test]
fn yaml_limits_and_broken_plist_or_forced_preference_are_different_states() {
    struct BrokenPreference;
    impl Preferences for BrokenPreference {
        fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
            (key == PreferenceKey::CodexConfig).then(|| PreferenceValue {
                value: Some("bad-encoding!".into()),
                forced: true,
            })
        }
    }
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(
        ".claude/output-styles/broken.md",
        "---\nname: [unterminated\n---\n",
    );
    f.home(
        ".claude/skills/loop/SKILL.md",
        "---\nname: loop\nmeta: &cycle {next: *cycle}\n---\n",
    );
    f.system(
        "Library/Managed Preferences/com.anthropic.claudecode.plist",
        "<plist><broken>",
    );
    f.home(".codex/config.toml", "model = 'fixture'\n");
    let report = scan_with_preferences(&f.roots, Arc::new(BrokenPreference));
    let claude = setup(&report, ToolId::ClaudeCode);
    assert!(claude.iter().any(|issue| issue.kind == KindId::OutputStyles
        && matches!(issue.reason, DiagnosticReason::Syntax { .. })));
    assert!(claude.iter().any(|issue| issue.kind == KindId::Skills
        && issue.reason == DiagnosticReason::Limit
        && issue.state == DiagnosticState::Unknown));
    let plist = claude
        .iter()
        .find(|issue| issue.reason == DiagnosticReason::InvalidPlist)
        .unwrap();
    assert_eq!(plist.kind, KindId::Settings);
    assert!(plist.source.lines.is_none());
    let codex = setup(&report, ToolId::Codex);
    let preference = codex
        .iter()
        .find(|issue| issue.reason == DiagnosticReason::InvalidPreference)
        .unwrap();
    assert!(
        report
            .report()
            .files
            .iter()
            .any(|file| file.id == preference.source.file
                && matches!(file.origin, FileOrigin::Preference { forced: true, .. }))
    );
}

#[test]
fn plugin_installation_evidence_and_configuration_selection_are_isolated() {
    let mut f = Fixture::new();
    f.home(
        ".claude/settings.json",
        "{\n  \"enabledPlugins\": {\"extra@sample\": true}\n}",
    );
    f.home(".claude/plugins/installed_plugins.json", "{");
    f.home(
        ".codex/config.toml",
        "[plugins.\"extra@sample\"]\nenabled = true\n",
    );
    f.home("orca/config.toml", "model = 'orca'\n");
    f.roots.added.push(f.path("orca"));
    let report = scan(&f.roots);
    let claude = setup(&report, ToolId::ClaudeCode);
    let unknown = claude
        .iter()
        .find(|issue| issue.reason == DiagnosticReason::PluginUnavailable)
        .unwrap();
    assert_eq!(unknown.state, DiagnosticState::Unknown);
    assert_eq!(unknown.source.lines.unwrap().from, 2);
    let codex = setup(&report, ToolId::Codex);
    let missing = codex
        .iter()
        .find(|issue| issue.reason == DiagnosticReason::PluginMissing)
        .unwrap();
    assert_eq!(missing.state, DiagnosticState::Problem);
    assert_eq!(missing.source.lines.unwrap().from, 2);
    let choices = report
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap();
    let orca = choices
        .setups
        .iter()
        .find(|setup| setup.home == "~/orca")
        .unwrap();
    let selected = rules::setup_diagnostics(
        report.report(),
        &[ShownSetup {
            tool: ToolId::Codex,
            setup: orca.id.clone(),
        }],
    );
    assert!(
        selected
            .iter()
            .find(|scope| scope.setup == orca.id)
            .unwrap()
            .diagnostics
            .is_empty()
    );
}

#[test]
fn project_repair_and_overrides_keep_claude_candidate_status_and_original_reference() {
    let f = Fixture::new();
    let repo = f.path("work/app");
    f.home(".claude.json", &json!({
        "projects": { repo.to_str().unwrap(): {"lastSessionId":"fixture", "hasTrustDialogAccepted":true} }
    }).to_string());
    f.home(".claude/settings.json", &json!({
        "model":"fixture", "statusLine":{"type":"command","command":format!("python3 '{}'", f.path("tools/gone.py").display())}
    }).to_string());
    let project_config = "work/app/.claude/settings.json";
    f.home(project_config, "{");
    let for_project = |scan: &Scan| {
        let setup = &scan.report().tools[0].setups[0];
        rules::project_configuration(scan.report(), setup, &setup.projects[0])
    };
    let result = for_project(&scan(&f.roots));
    let settings = result.settings.unwrap();
    assert_eq!(settings.unresolved.len(), 1);
    assert_eq!(settings.count, 0);
    assert!(
        settings
            .merged
            .iter()
            .any(|row| row.key == "model" && row.value.as_ref().unwrap().text == "fixture")
    );
    f.home(
        project_config,
        r#"{"statusLine":{"type":"command","command":"echo repaired"}}"#,
    );
    let fixed = for_project(&scan(&f.roots));
    assert!(fixed.settings.unwrap().unresolved.is_empty());
    assert!(
        fixed
            .diagnostics
            .iter()
            .any(|issue| issue.kind == KindId::Settings
                && issue.reason
                    == DiagnosticReason::Reference {
                        problem: ReferenceProblem::Missing
                    }
                && issue.state == DiagnosticState::Inactive)
    );
    assert!(
        !fixed
            .diagnostics
            .iter()
            .any(|issue| issue.state == DiagnosticState::Problem)
    );
}

#[test]
fn codex_cwd_and_uncertain_paths_do_not_turn_existing_files_into_missing_references() {
    let f = Fixture::new();
    f.home("project/services/server.py", "print('fixture')\n");
    f.home("releases/v1/validate.py", "print('fixture')\n");
    f.home("releases/v1/bin/entry", "");
    let link = f.link(&f.path("releases/v1/bin"), "tools/current");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level='trusted'\n",
            f.path("project").display()
        ),
    );
    f.home(
        "project/.codex/config.toml",
        &format!(
            "[mcp_servers.local]\ncommand='python3'\nargs=['server.py']\ncwd='{}'\n",
            f.path("project/services").display()
        ),
    );
    f.home(".claude/settings.json", &json!({"hooks":{"Stop":[{"hooks":[
        {"type":"command","command":format!("python3 '{}/../validate.py'", link.display())},
        {"type":"command","command":format!("python3 '{}/••••••••.py'", f.path("tools").display())}
    ]}]}}).to_string());
    let report = scan(&f.roots);
    let codex = &report.report().tools[1].setups[0];
    let project = rules::project_configuration(report.report(), codex, &codex.projects[0]);
    assert!(
        !project
            .diagnostics
            .iter()
            .any(|issue| issue.kind == KindId::CodexMcp)
    );
    let claude = setup(&report, ToolId::ClaudeCode);
    assert_eq!(claude.len(), 2, "{claude:?}");
    assert!(claude.iter().all(|issue| {
        issue.state == DiagnosticState::Unknown
            && issue.reason
                == DiagnosticReason::Reference {
                    problem: ReferenceProblem::Unavailable,
                }
    }));
}

#[test]
fn diagnostics_are_available_from_the_same_snapshot_after_disk_access_is_withdrawn() {
    let f = Fixture::new();
    let secret = format!("sk-proj-{}", "s".repeat(60));
    f.home(
        ".claude/settings.json",
        &json!({"env": {"ANTHROPIC_API_KEY": secret}, "hooks": {"Stop":[{"hooks":[
            {"type":"command","command":false}
        ]}]}})
        .to_string(),
    );
    let data = scan(&f.roots);
    let expected = setup(&data, ToolId::ClaudeCode);
    assert!(
        expected
            .iter()
            .any(|issue| matches!(issue.reason, DiagnosticReason::RequiredFields { .. }))
    );
    assert!(!serde_json::to_string(&expected).unwrap().contains(&secret));
    assert!(
        !serde_json::to_string(data.report())
            .unwrap()
            .contains(&secret)
    );
    let file = data
        .report()
        .files
        .iter()
        .find(|file| file.path == "~/.claude/settings.json")
        .unwrap();
    assert!(!data.read_file(&file.id).unwrap().text.contains(&secret));
    let _deny_disk = layerglass_core::ReadScope::new(None);
    assert_eq!(setup(&data, ToolId::ClaudeCode), expected);
}

#[test]
fn remote_reference_and_remote_settings_link_are_unconfirmed_without_a_read() {
    let f = Fixture::new();
    let remote = f.path("remote-fixture");
    f.home("remote-fixture/data.py", "print('fixture')\n");
    f.home("remote-fixture/settings.json", r#"{"model":"remote"}"#);
    f.link(&remote.join("settings.json"), ".claude/settings.json");
    f.home(".claude/CLAUDE.md", "@../remote-fixture/settings.json\n");
    f.home(".codex/hooks.json", &json!({"hooks": {"Stop": [{"hooks":[
        {"type": "command", "command": format!("python3 '{}'", remote.join("data.py").display())}
    ]}]}}).to_string());
    let _mounts = layerglass_core::ReadScope::new(Some(vec![
        layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        },
        layerglass_core::MountedVolume {
            path: remote.as_os_str().as_encoded_bytes().to_vec(),
            flags: 0,
        },
    ]));
    let data = scan(&f.roots);
    assert!(setup(&data, ToolId::ClaudeCode).iter().any(|issue| {
        issue.kind == KindId::Settings
            && issue.reason == DiagnosticReason::Unreadable
            && issue.state == DiagnosticState::Unknown
    }));
    assert!(setup(&data, ToolId::Codex).iter().any(|issue| {
        issue.kind == KindId::CodexHooks
            && issue.reason
                == DiagnosticReason::Reference {
                    problem: ReferenceProblem::Unavailable,
                }
            && issue.state == DiagnosticState::Unknown
    }));
    assert!(
        !data
            .report()
            .files
            .iter()
            .any(|file| file.path.ends_with("data.py"))
    );
}

#[test]
fn codex_script_uses_the_actual_argument_source_and_keeps_masked_cwd_out_of_the_report() {
    let f = Fixture::new();
    let secret = format!("sk-proj-{}", "s".repeat(60));
    f.home(&format!("private/{secret}/server.py"), "print('fixture')\n");
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.\"{}\"]\ntrust_level='trusted'\n[mcp_servers.local]\ncommand='python3'\n",
            f.path("project").display()
        ),
    );
    f.home("project/.codex/config.toml", &format!(
        "[mcp_servers.local]\nargs = [\n './tools/missing.py',\n]\n[mcp_servers.private]\ncommand='python3'\nargs=['server.py']\ncwd='{}'\n",
        f.path(&format!("private/{secret}")).display()));
    let data = scan(&f.roots);
    assert!(
        !serde_json::to_string(data.report())
            .unwrap()
            .contains(&secret)
    );
    let setup = &data.report().tools[1].setups[0];
    let project = rules::project_configuration(data.report(), setup, &setup.projects[0]);
    assert!(
        !serde_json::to_string(&project.diagnostics)
            .unwrap()
            .contains(&secret)
    );
    let issue = project
        .diagnostics
        .iter()
        .find(|issue| {
            issue.kind == KindId::CodexMcp
                && issue.reason
                    == DiagnosticReason::Reference {
                        problem: ReferenceProblem::Missing,
                    }
        })
        .unwrap();
    assert_eq!(named_file(&data, issue), "~/project/.codex/config.toml");
    assert_eq!(issue.source.lines.unwrap().from, 3);
    assert!(project.diagnostics.iter().any(|issue| {
        issue.state == DiagnosticState::Unknown
            && issue.reason
                == DiagnosticReason::Reference {
                    problem: ReferenceProblem::Unavailable,
                }
            && issue.source.lines.is_some_and(|lines| lines.from == 7)
    }));
}

#[test]
fn a_parent_segment_after_a_symlink_does_not_load_a_different_existing_import() {
    let f = Fixture::new();
    f.home("tools/guide.md", "Different file");
    f.home(
        "releases/v1/guide.md",
        "Guide beside the actual linked directory",
    );
    f.home("releases/v1/bin/marker", "");
    let link = f.link(&f.path("releases/v1/bin"), "tools/current");
    f.home(
        ".claude/CLAUDE.md",
        &format!("Guide\n@{}/../guide.md\n", link.display()),
    );
    let data = scan(&f.roots);
    let issues = setup(&data, ToolId::ClaudeCode);
    let [issue] = issues.as_slice() else {
        panic!("{issues:?}")
    };
    assert_eq!(
        issue.reason,
        DiagnosticReason::Reference {
            problem: ReferenceProblem::Unavailable
        }
    );
    assert_eq!(issue.state, DiagnosticState::Unknown);
    assert_eq!(issue.source.lines.unwrap().from, 2);
    assert!(
        !data
            .report()
            .files
            .iter()
            .any(|file| file.name == "guide.md")
    );
}

#[test]
fn command_arguments_keep_their_positions_and_directory_entries_need_session_evidence() {
    let f = Fixture::new();
    f.home("toolbox/__main__.py", "print('fixture')\n");
    f.home("toolbox/index.js", "console.log('fixture')\n");
    f.home("extension.js", "console.log('fixture')\n");
    f.home(
        ".claude/settings.json",
        &json!({"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":"python3","args":[false,f.path("absent.py")]},
            {"type":"command","command":format!("python3 '{}'", f.path("toolbox").display())},
            {"type":"command","command":format!("node '{}'", f.path("toolbox").display())},
            {"type":"command","command":format!("node '{}'", f.path("extension").display())},
            {"type":"command","command":format!("node '{}'", f.path("no-entry.js").display())}
        ]}]}})
        .to_string(),
    );
    let data = scan(&f.roots);
    let issues = setup(&data, ToolId::ClaudeCode);
    let unknown = issues
        .iter()
        .filter(|issue| issue.state == DiagnosticState::Unknown)
        .count();
    assert_eq!(unknown, 3, "{issues:?}");
    let problems: Vec<_> = issues
        .iter()
        .filter(|issue| issue.state == DiagnosticState::Problem)
        .collect();
    assert_eq!(problems.len(), 1, "{issues:?}");
    assert_eq!(
        problems[0].reason,
        DiagnosticReason::Reference {
            problem: ReferenceProblem::Missing
        }
    );
}

#[test]
fn a_script_link_does_not_expose_the_real_target_name_or_path() {
    let f = Fixture::new();
    let secret = format!("sk-proj-{}", "s".repeat(60));
    let target = f.home(&format!("private/{secret}/server.py"), "print('fixture')\n");
    let alias = f.link(&target, "services/server.py");
    f.home(
        ".codex/config.toml",
        &format!(
            "[mcp_servers.local]\ncommand='python3'\nargs=['server.py']\ncwd='{}'\n",
            alias.parent().unwrap().display()
        ),
    );
    let data = scan(&f.roots);
    assert!(
        !serde_json::to_string(data.report())
            .unwrap()
            .contains(&secret)
    );
    let script = data
        .report()
        .files
        .iter()
        .find(|file| file.path == "~/services/server.py")
        .unwrap();
    assert!(
        script
            .link_to
            .as_ref()
            .is_some_and(|path| path.contains("••••••••"))
    );
    assert!(setup(&data, ToolId::Codex).is_empty());
}

#[test]
fn another_tools_reference_does_not_inherit_a_settings_definition_error() {
    let f = Fixture::new();
    let path = f.home(".claude/settings.json", "[]");
    f.home(
        ".codex/config.toml",
        &format!("model_instructions_file = {path:?}\n"),
    );
    let data = scan(&f.roots);
    assert!(
        setup(&data, ToolId::ClaudeCode)
            .iter()
            .any(|d| d.kind == KindId::Settings)
    );
    assert!(
        !setup(&data, ToolId::Codex)
            .iter()
            .any(|d| d.kind == KindId::Settings)
    );
}

#[test]
fn a_file_read_after_its_placeholders_are_replaced_is_not_reported_as_broken() {
    for (text, state) in [
        (
            r#"{"snapshots": {env:SNAPSHOTS}}"#,
            DiagnosticState::Unknown,
        ),
        (r#"{"snapshots": }"#, DiagnosticState::Problem),
    ] {
        let f = Fixture::new();
        f.home(".config/opencode/opencode.json", text);
        let data = scan(&f.roots);
        let issues = setup(&data, "openCode".to_string().try_into().unwrap());
        let [issue] = issues.as_slice() else {
            panic!("{issues:?}")
        };
        assert_eq!(issue.state, state, "{text}");
        assert!(matches!(issue.reason, DiagnosticReason::Syntax { .. }));
    }
}

#[test]
fn project_mcp_arguments_and_cwd_cannot_borrow_a_personal_commands_scope() {
    for cwd in [false, true] {
        let f = Fixture::new();
        let target = f.home("outside/run.py", "outsidemarker");
        f.link(&target, "project/link.py");
        let (personal, local) = if cwd {
            (
                "args=['run.py']",
                format!("cwd='{}'", f.path("outside").display()),
            )
        } else {
            ("", "args=['./link.py']".to_owned())
        };
        f.home(".codex/config.toml",&format!("[projects.\"{}\"]\ntrust_level='trusted'\n[mcp_servers.local]\ncommand='python3'\n{personal}\n",f.path("project").display()));
        f.home(
            "project/.codex/config.toml",
            &format!("[mcp_servers.local]\n{local}\n"),
        );
        let s = scan(&f.roots);
        let setup = &s.report().tools[1].setups[0];
        let project = rules::project_configuration(s.report(), setup, &setup.projects[0]);
        assert!(
            project
                .diagnostics
                .iter()
                .any(|issue| issue.kind == KindId::CodexMcp
                    && issue.reason
                        == DiagnosticReason::Reference {
                            problem: ReferenceProblem::OutsideScope
                        }),
            "{:?}",
            project.diagnostics
        );
        assert!(
            !s.report()
                .files
                .iter()
                .any(|f| f.path == "~/project/link.py" || f.path == "~/outside/run.py")
        );
    }
}

#[test]
fn diagnostic_uses_the_masked_path_of_a_missing_reference() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(
        ".claude/CLAUDE.md",
        "参考\n@./中文/sk-synthetic123456789012345678901234567890.md\n",
    );
    let issues = setup(&scan(&f.roots), ToolId::ClaudeCode);
    let target = issues.iter().find_map(|d| d.target.as_deref()).unwrap();
    assert!(!target.contains("synthetic"), "{target}");
}

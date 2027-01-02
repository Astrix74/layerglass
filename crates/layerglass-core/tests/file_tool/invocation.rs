//! Checks how each tool handles manual invocation, automatic invocation conditions, and unavailable
//! declarations.
#[path = "invocation/agents.rs"]
mod agents;

use crate::fixtures::Fixture;
use crate::reported::{declaration, read};
use serde_json::{Value, json};

fn invocation(f: &Fixture, tool: &str, name: &str) -> Value {
    let c = read(f, tool, None);
    let item = c
        .items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("{tool} is missing {name}"));
    json!(declaration(item))["invocation"].clone()
}

fn markdown(f: &Fixture, path: &str, extra: &str) {
    f.home(
        path,
        &format!("---\nname: review\ndescription: Review changes\n{extra}\n---\nReview."),
    );
}

#[test]
fn skills_use_each_tools_command_and_automatic_invocation_rules() {
    for (tool, path, command) in [
        (
            "Kimi Code",
            ".kimi-code/skills/review/SKILL.md",
            "/skill:review",
        ),
        (
            "OpenCode",
            ".config/opencode/skills/review/SKILL.md",
            "@review",
        ),
        ("ZCode", ".zcode/skills/review/SKILL.md", "$review"),
        (
            "OpenClaw",
            ".openclaw/skills/review/SKILL.md",
            "/skill review",
        ),
        (
            "Antigravity CLI",
            ".gemini/config/skills/review/SKILL.md",
            "/review",
        ),
    ] {
        let f = Fixture::new();
        markdown(&f, path, "");
        let result = invocation(&f, tool, "review");
        assert_eq!(result["command"], command, "{tool}");
        assert_eq!(result["manual"], true, "{tool}");
        assert_eq!(result["automatic"], true, "{tool}");
    }
}

#[test]
fn independent_skill_switches_do_not_offer_disallowed_commands() {
    for (tool, path, extra, manual, automatic, field) in [
        (
            "Kimi Code",
            ".kimi-code/skills/review/SKILL.md",
            "disableModelInvocation: true",
            true,
            false,
            "disableModelInvocation",
        ),
        (
            "OpenCode",
            ".config/opencode/skills/review/SKILL.md",
            "metadata:\n  opencode/autoinvoke: false",
            true,
            false,
            "metadata.opencode/autoinvoke",
        ),
        (
            "OpenClaw",
            ".openclaw/skills/review/SKILL.md",
            "user-invocable: false\ndisable-model-invocation: true",
            false,
            false,
            "user-invocable",
        ),
        (
            "Antigravity CLI",
            ".gemini/config/skills/review/SKILL.md",
            "disable-slash-command: true",
            false,
            true,
            "disable-slash-command",
        ),
    ] {
        let f = Fixture::new();
        markdown(&f, path, extra);
        let result = invocation(&f, tool, "review");
        assert_eq!(result["manual"], manual, "{tool}");
        assert_eq!(result["automatic"], automatic, "{tool}");
        assert_eq!(result["command"].is_string(), manual);
        assert!(result["fields"].as_array().unwrap().contains(&json!(field)));
    }
}

#[test]
fn slash_commands_do_not_imply_automatic_invocation() {
    for (tool, path) in [
        ("ZCode", ".zcode/commands/review.md"),
        ("OpenCode", ".config/opencode/commands/review.md"),
    ] {
        let f = Fixture::new();
        f.home(path, "Review this patch.");
        let result = invocation(&f, tool, "review");
        assert_eq!(result["command"], "/review", "{tool}");
        assert_eq!(result["automatic"], Value::Null);
    }
}

#[test]
fn field_precedence_and_manual_only_forms_are_preserved() {
    for (tool, path, extra, automatic, field) in [
        (
            "Kimi Code",
            ".kimi-code/skills/review/SKILL.md",
            "type: flow",
            false,
            "type",
        ),
        (
            "Kimi Code",
            ".kimi-code/skills/review/SKILL.md",
            "disable-model-invocation: true",
            false,
            "disable-model-invocation",
        ),
        (
            "OpenCode",
            ".config/opencode/skills/review/SKILL.md",
            "disable-model-invocation: true\nmetadata:\n  opencode/autoinvoke: 'yes'",
            true,
            "metadata.opencode/autoinvoke",
        ),
        (
            "OpenClaw",
            ".openclaw/skills/review/SKILL.md",
            "disable-model-invocation: true",
            false,
            "disable-model-invocation",
        ),
    ] {
        let f = Fixture::new();
        markdown(&f, path, extra);
        let way = invocation(&f, tool, "review");
        assert_eq!(way["manual"], true, "{tool}");
        assert_eq!(way["automatic"], automatic, "{tool}");
        assert_eq!(way["fields"], json!([field]));
    }
}

#[test]
fn reference_skills_and_aliases_follow_kimis_catalog() {
    let f = Fixture::new();
    let path = ".kimi-code/skills/review/SKILL.md";
    markdown(&f, path, "type: reference");
    let way = invocation(&f, "Kimi Code", "review");
    assert_eq!(way["manual"], false);
    assert_eq!(way["automatic"], false);
    assert_eq!(way["fields"], json!(["type"]));
    markdown(
        &f,
        path,
        "disableModelInvocation: true\ndisable_model_invocation: false",
    );
    let way = invocation(&f, "Kimi Code", "review");
    assert_eq!(way["automatic"], true);
    assert_eq!(way["fields"], json!(["disable_model_invocation"]));
}

#[test]
fn antigravity_lists_workflow_commands_and_discovery() {
    let f = Fixture::new();
    f.home(".gemini/config/global_workflows/ship.md", "steps");
    let way = invocation(&f, "Antigravity CLI", "ship");
    assert_eq!(way["command"], "/ship");
    assert_eq!(way["automatic"], true);
}

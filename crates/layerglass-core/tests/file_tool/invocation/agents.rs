//! Checks how main agent selection, subagent delegation, and merging settings with the same name
//! affect invocation.
use super::*;

#[test]
fn agents_only_offer_documented_forms_of_delegation() {
    for (tool, path, extra, command, automatic) in [
        (
            "Kimi Code",
            ".kimi-code/agents/review.md",
            "",
            "kimi --agent review",
            None,
        ),
        (
            "ZCode",
            ".zcode/agents/review.md",
            "",
            "@review",
            Some(true),
        ),
        (
            "OpenCode",
            ".config/opencode/agents/review.md",
            "mode: primary",
            "/agents",
            Some(false),
        ),
        (
            "Antigravity CLI",
            ".gemini/config/agents/review.md",
            "subagent: false",
            "/agents",
            Some(false),
        ),
    ] {
        let f = Fixture::new();
        markdown(&f, path, extra);
        let result = invocation(&f, tool, "review");
        assert_eq!(result["command"], command, "{tool}");
        assert_eq!(result["automatic"], json!(automatic), "{tool}");
    }
}

#[test]
fn openclaw_agents_use_the_registered_id() {
    let f = Fixture::new();
    f.home(".openclaw/openclaw.json", "{agents:{entries:{review:{}}}}");
    let way = invocation(&f, "OpenClaw", "review");
    assert_eq!(way["command"], "openclaw agent --agent review --message …");
    assert_eq!(way["automatic"], Value::Null);
}

#[test]
fn delegation_only_agents_have_no_manual_entry() {
    for (tool, path, extra) in [
        (
            "OpenCode",
            ".config/opencode/agents/review.md",
            "mode: subagent",
        ),
        (
            "Antigravity CLI",
            ".gemini/config/agents/review.md",
            "mainAgent: false",
        ),
    ] {
        let f = Fixture::new();
        markdown(&f, path, extra);
        let way = invocation(&f, tool, "review");
        assert_eq!(way["manual"], false, "{tool}");
        assert_eq!(way["command"], Value::Null);
        assert_eq!(way["automatic"], true);
    }
}

#[test]
fn opencode_uses_the_skill_id_and_merges_agent_fields_before_deciding() {
    let f = Fixture::new();
    markdown(&f, ".config/opencode/skills/other/SKILL.md", "");
    f.home(
        ".config/opencode/opencode.json",
        r#"{"agents":{"review":{"mode":"all"}}}"#,
    );
    markdown(&f, ".config/opencode/agents/review.md", "");
    let c = read(&f, "OpenCode", None);
    let rows: Vec<_> = c
        .items
        .iter()
        .filter(|i| i.name == "review")
        .map(|i| declaration(i).invocation.as_ref().unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    for way in rows {
        assert_eq!(way.command.as_deref(), Some("/agents"));
        assert_eq!(way.automatic, Some(true));
        assert_eq!(way.fields, ["mode"]);
    }
    assert_eq!(invocation(&f, "OpenCode", "other")["command"], "@other");
}

#[test]
fn opencode_legacy_modes_are_always_primary_agents() {
    let f = Fixture::new();
    markdown(&f, ".config/opencode/modes/review.md", "mode: subagent");
    f.home(
        ".config/opencode/opencode.json",
        r#"{"mode":{"writer":{"mode":"all"}}}"#,
    );
    for name in ["review", "writer"] {
        let way = invocation(&f, "OpenCode", name);
        assert_eq!(way["command"], "/agents", "{name}");
        assert_eq!(way["automatic"], false, "{name}");
    }
}

#[test]
fn opencode_agent_overrides_inherit_the_builtin_mode_and_visibility() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json",r#"{"agents":{"general":{"description":"Custom"},"title":{"description":"New title"},"explore":{"mode":"all"}}}"#);
    for (name, manual, automatic) in [
        ("general", false, true),
        ("title", false, false),
        ("explore", true, true),
    ] {
        let way = invocation(&f, "OpenCode", name);
        assert_eq!(way["manual"], manual, "{name}");
        assert_eq!(way["automatic"], automatic, "{name}");
    }
}

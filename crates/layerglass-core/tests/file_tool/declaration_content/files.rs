use super::*;
use layerglass_core::{
    PreviewDirectory,
    model::{FileState, MarkKind},
};

#[test]
fn top_level_hooks_do_not_repeat_the_configuration_or_manifest() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        "default_model = 'test'\n[[hooks]]\nevent = 'Stop'\ncommand = 'check'\n",
    );
    let root = f.path(".kimi-code/plugins/managed/kit");
    f.home(
        ".kimi-code/plugins/installed.json",
        &json!({"plugins":[{"id":"kit","root":root,"enabled":true}]}).to_string(),
    );
    f.home(
        ".kimi-code/plugins/managed/kit/kimi.plugin.json",
        r#"{"name":"kit","version":"1.0.0","hooks":[{"event":"PreToolUse","command":"run"}]}"#,
    );
    let c = read(&f, "Kimi Code", None);
    for name in ["Stop", "PreToolUse"] {
        let hook = row(&c, name);
        assert_eq!(hook.owner, Some(FieldOwner::Hook));
        assert!(hook.fields.is_empty());
        assert!(matches!(&hook.content,Some(Content::Hook(h)) if h.event==name));
    }
}

#[test]
fn markdown_and_inline_definitions_keep_their_distinct_fields() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/commands/ship.md",
        "---\ndescription: push\nagent: writer\n---\nRun",
    );
    f.home(
        ".config/opencode/agents/a.md",
        "---\nname: writer\ndescription: writes\nmodel: custom\n---\nPlan",
    );
    f.home(".config/opencode/AGENTS.md", "---\nname: help\n---\nGuide");
    f.home(
        OC,
        r#"{"agents":{"review":{"name":"alternate","description":"checker","model":"one"}},
            "commands":{"test":{"name":"test","template":"check"}}}"#,
    );
    let c = read(&f, "OpenCode", None);
    for (name, owner, expected) in [
        ("ship", FieldOwner::Command, vec!["agent"]),
        ("writer", FieldOwner::Subagent, vec!["model"]),
        ("review", FieldOwner::Subagent, vec!["name", "model"]),
        ("test", FieldOwner::Command, vec!["template"]),
    ] {
        let d = row(&c, name);
        assert_eq!(d.owner, Some(owner));
        assert!(d.content.is_none());
        assert_eq!(fields(d), expected, "{name}");
    }
    assert_eq!(row(&c, "review").fields[0].value.text, "alternate");
    assert!(row(&c, "AGENTS.md").fields.is_empty());
}

#[test]
fn plugin_marks_point_to_a_field_but_details_describe_the_manifest() {
    let f = Fixture::new();
    let managed = ".kimi-code/plugins/managed/kit";
    f.home(
        ".kimi-code/plugins/installed.json",
        &json!({"plugins":[
            {"id":"kit","root":f.path(managed),"enabled":true},
            {"id":"other","root":f.path(".kimi-code/missing"),"enabled":false}
        ]})
        .to_string(),
    );
    f.home(
        ZC,
        &json!({"plugins":{"dirs":[f.path("tools/kit")]}}).to_string(),
    );
    f.home(OW, "{plugins:{enabled:true}}");
    for (tool, path) in [
        (
            "Kimi Code",
            ".kimi-code/plugins/managed/kit/kimi.plugin.json",
        ),
        ("ZCode", "tools/kit/.zcode-plugin/plugin.json"),
        ("Antigravity CLI", ".gemini/config/plugins/kit/plugin.json"),
        (
            "OpenClaw",
            ".openclaw/extensions/kit/.claude-plugin/plugin.json",
        ),
    ] {
        f.home(
            path,
            "{\n\"name\":\"kit\",\n\"description\":\"kit plugin\",\n\"version\":\"1.0.0\"}",
        );
        let c = read(&f, tool, None);
        let i = item(&c, "kit");
        let d = declaration(i);
        let folder = d.contents.as_ref().unwrap();
        assert!(folder.path.ends_with("/kit"), "{tool}");
        assert!(
            !c.scan
                .directory_page(&folder.id, 0)
                .unwrap()
                .rows
                .is_empty()
        );
        assert_eq!(d.owner, Some(FieldOwner::Plugin));
        assert_eq!(fields(d), ["version"], "{tool}");
        assert_eq!(d.fields[0].value.text, "1.0.0");
        assert!(d.content.is_none());
        assert_eq!(i.lines.unwrap().from, 2);
        let view = c.scan.read_file_for_tool(&i.file, Some(d.tool)).unwrap();
        assert!(
            view.marks.iter().any(|m| m.item.as_ref() == Some(&i.id)
                && m.kind == MarkKind::Defines
                && m.line == 2),
            "{tool}"
        );
        if tool == "Kimi Code" {
            let record = row(&c, "other");
            assert!(record.contents.is_none());
            assert_eq!(fields(record), ["enabled", "id", "root"]);
            assert!(
                record
                    .fields
                    .iter()
                    .any(|f| f.name == "id" && f.value.text == "other")
            );
        }
    }
}

#[test]
fn invalid_manifest_points_to_the_error_but_keeps_the_other_fields() {
    let f = Fixture::new();
    f.home(
        ZC,
        &json!({"plugins":{"dirs":[f.path("tools/kit")]}}).to_string(),
    );
    f.home(
        "tools/kit/.zcode-plugin/plugin.json",
        "{\"name\":\"kit\",\n\"userConfig\":123,\"version\":\"1\"}",
    );
    let c = read(&f, "ZCode", None);
    assert_eq!(item(&c, "kit").lines.unwrap().from, 2);
    assert_eq!(fields(row(&c, "kit")), ["userConfig", "version"]);
}

#[test]
fn invalid_oversized_and_out_of_scope_files_do_not_supply_values() {
    let f = Fixture::new();
    f.home(OC, r#"{"model":"hidden","#);
    f.home(
        ".config/opencode/opencode.jsonc",
        &format!("{{\"model\":\"{}\"}}", "x".repeat(5 * 1024 * 1024)),
    );
    let outside = f.home("other.json", r#"{"model":"outside"}"#);
    f.link(&outside, "repo/opencode.json");
    let preview = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&preview));
    for path in [OC, ".config/opencode/opencode.jsonc", "repo/opencode.json"] {
        let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
        match path {
            OC => assert!(file.error.is_some()),
            "repo/opencode.json" => assert!(c.blocked(file)),
            _ => assert_eq!(file.state, FileState::TooLarge),
        }
        let d = c.first(file);
        assert!(d.content.is_none() && d.fields.is_empty());
        let serialized = json!(d);
        assert!(serialized.get("fields").is_none() && serialized.get("content").is_none());
    }
}

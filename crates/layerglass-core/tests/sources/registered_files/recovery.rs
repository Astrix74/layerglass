use super::*;

const AG: &str = ".gemini/antigravity-cli/settings.json";
const ZC: &str = ".zcode/cli/config.json";

fn check_secrets(tool: &str, path: &str, raw: &str, values: &[&str], valid: bool) {
    let f = Fixture::new();
    f.home(path, &format!("{raw}\n{}", " ".repeat(18_000)));
    let c = read(&f, tool, None);
    let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
    assert_eq!(file.error.is_none(), valid, "{raw}");
    assert!(c.scan.file_preview(&file.id).unwrap().is_some());
    hidden(&c.scan, file, values);
    let parts = revealed(&c.scan, file);
    for value in values {
        assert!(parts.iter().any(|p| p.contains(value)), "{raw}");
    }
}

#[test]
fn damaged_json_uses_line_and_multiline_fallbacks() {
    for raw in [
        "{ token: \"unfinishedValue",
        "{\n token: \"unfinishedValue",
        "{\n 'token':\n    \"unfinishedValue\" }",
        "{ 'token':\n    \"unfinishedValue\" }",
    ] {
        for (tool, path) in [("Claude Code", ".claude/settings.json"), ("OpenCode", OC)] {
            check_secrets(tool, path, raw, &["unfinishedValue"], false);
        }
    }
    for raw in [
        "{ 'token': firstWord moreWords }",
        "{\n 'token': firstWord moreWords }",
    ] {
        check_secrets(
            "Claude Code",
            ".claude/settings.json",
            raw,
            &["firstWord", "moreWords"],
            false,
        );
    }
}

#[test]
fn damaged_jsonc_still_masks_url_passwords() {
    check_secrets(
        "OpenCode",
        OC,
        r#"{"u": https://me:虚构密码@host/x}"#,
        &["虚构密码"],
        false,
    );
}

#[test]
fn commented_credentials_and_containers_are_masked_together() {
    for (tool, path) in [("OpenCode", OC), ("OpenClaw", OW)] {
        for raw in [
            r#"// "token": ["firstValue", "secondValue"]"#,
            r#"// "credentials": {"a": "firstValue"}"#,
            r#"/* "token": "firstValue */"#,
            "// \"credentials\": {\n//   \"a\": \"firstValue\"\n// }",
            "/* \"credentials\": {\n *   \"a\": \"firstValue\"\n * } */",
            "/* \"credentials\": { */  /* \"a\": \"firstValue\" } */",
        ] {
            let values = if raw.contains("secondValue") {
                &["firstValue", "secondValue"][..]
            } else {
                &["firstValue"][..]
            };
            check_secrets(
                tool,
                path,
                &format!("{{\n{raw}\n\"visible\":true}}"),
                values,
                true,
            );
        }
    }
}

#[test]
fn oversized_registered_files_check_links_on_every_page() {
    let content = "pageValue ".repeat(512 * 1024);
    for (tool, path) in [
        ("OpenCode", OC),
        ("ZCode", ZC),
        ("Kimi Code", ".kimi-code/config.toml"),
        ("OpenClaw", OW),
        ("Antigravity CLI", AG),
    ] {
        let f = Fixture::new();
        let p = f.home(path, &content);
        let c = read(&f, tool, None);
        let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
        assert_eq!(file.state, FileState::TooLarge, "{tool}");
        let view = c.scan.read_file(&file.id).unwrap();
        assert_eq!(view.state, FileState::TooLarge);
        assert!(view.text.is_empty());
        let first = c.scan.file_page(&file.id, 0, false).unwrap();
        assert!(first.count > 1);
        for index in [0, first.count - 1] {
            let page = c.scan.file_page(&file.id, index, false).unwrap();
            assert_eq!(page.index, index);
            assert!(page.masked && !page.text.contains("pageValue"));
            assert!(
                c.scan
                    .file_page(&file.id, index, true)
                    .unwrap()
                    .text
                    .contains("pageValue")
            );
        }
        std::fs::hard_link(p, f.path("another")).unwrap();
        assert!(c.scan.file_page(&file.id, 0, false).is_err());
        assert!(c.scan.file_page(&file.id, first.count - 1, true).is_err());
    }
}

#[test]
fn a_file_its_tool_skips_for_size_is_not_reported_as_our_limit() {
    let f = Fixture::new();
    let long = "x".repeat(5 * 1024 * 1024);
    f.home(OW, "{}");
    f.home(
        ".openclaw/skills/big/SKILL.md",
        &format!("---\nname: big\ndescription: example\n---\n{long}"),
    );
    f.home(OC, &format!(r#"{{"model":"{long}"}}"#));
    let c = read(&f, "OpenClaw", None);
    let skill = c.files.iter().find(|m| m.name == "SKILL.md").unwrap();
    assert_eq!(skill.state, FileState::TooLarge);
    assert_eq!(c.first(skill).reason, Reason::TooLarge);
    assert!(issues(&c.scan, skill).is_empty());
    let c = read(&f, "OpenCode", None);
    let config = c.files.iter().find(|m| m.path.ends_with(OC)).unwrap();
    let [issue] = issues(&c.scan, config).try_into().unwrap();
    assert_eq!(issue.reason, DiagnosticReason::Limit);
}

#[test]
fn registered_json_ignores_one_bom_only_for_supporting_tools() {
    for (tool, path, accepts) in [
        ("OpenCode", OC, true),
        ("Antigravity CLI", AG, true),
        ("Antigravity CLI", ".gemini/config/mcp_config.json", true),
        ("OpenClaw", OW, true),
        ("Claude Code", ".claude/settings.json", false),
        ("Codex", ".codex/hooks.json", false),
        ("ZCode", ZC, false),
        ("Kimi Code", ".kimi-code/mcp.json", false),
    ] {
        let f = Fixture::new();
        f.home(path, "\u{feff}{\"model\":\"sample\"}");
        let c = read(&f, tool, None);
        let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
        let view = c.scan.read_file(&file.id).unwrap();
        assert_eq!(file.error.is_none(), accepts, "{tool}");
        assert_eq!(view.text.starts_with('{'), accepts, "{tool}");
        if accepts {
            assert!(
                c.entries(file)
                    .all(|i| declaration(i).reason != Reason::Malformed)
            );
        }
    }
}

#[test]
fn antigravity_settings_remain_strict_after_bom() {
    for (raw, column) in [("{\"key\":1,}", 9), ("\u{feff}{}", 1)] {
        let f = Fixture::new();
        f.home(AG, &format!("\u{feff}{raw}"));
        let c = read(&f, "Antigravity CLI", None);
        let file = &c.files[0];
        assert_eq!(file.error.as_ref().unwrap().column, column);
        assert_eq!(c.scan.read_file(&file.id).unwrap().text, raw);
    }
}

#[test]
fn valid_json_keeps_individual_secret_numbers() {
    for (tool, path) in [
        ("Claude Code", ".claude/settings.json"),
        ("OpenCode", OC),
        ("OpenClaw", OW),
    ] {
        let f = Fixture::new();
        let raw = r#"{
  "credentials": {"a": "firstValue", "b": ["secondValue", 12345678]}, "visible": true,
  "token": "lastValue", "mode": "public"
}"#;
        f.home(path, &format!("{raw}\n{}", " ".repeat(18_000)));
        let c = read(&f, tool, None);
        let file = &c.files[0];
        assert!(file.error.is_none());
        let values = ["firstValue", "secondValue", "12345678", "lastValue"];
        assert_eq!(revealed(&c.scan, file), values);
        hidden(&c.scan, file, &values);
        assert!(
            c.scan
                .file_preview(&file.id)
                .unwrap()
                .unwrap()
                .contains("public")
        );
    }
}

#[test]
fn oversized_registered_pages_require_live_project_access() {
    let f = Fixture::new();
    f.home("project/opencode.json", &"x".repeat(5 * 1024 * 1024));
    let grant = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&grant));
    let id = &c
        .files
        .iter()
        .find(|m| m.path.ends_with("project/opencode.json"))
        .unwrap()
        .id;
    let page = c.scan.file_page(id, 0, false).unwrap();
    drop(grant);
    assert!(c.scan.file_page(id, 0, false).is_err());
    assert!(c.scan.file_page(id, page.count - 1, true).is_err());
}

#[test]
fn antigravity_accepts_markdown_headers_with_bom() {
    let f = Fixture::new();
    f.home(
        ".gemini/skills/demo/SKILL.md",
        "\u{feff}---\nname: demo\ndescription: example\n---\nbody",
    );
    let c = read(&f, "Antigravity CLI", None);
    assert_eq!(c.first(&c.files[0]).state, declaration::State::Selected);
    assert!(c.files[0].error.is_none());
}

#[test]
fn oversized_settings_leave_the_rule_budget_for_other_files() {
    let f = Fixture::new();
    f.home(OC, &"x".repeat(8 * 1024 * 1024));
    f.home(".config/opencode/opencode.jsonc", r#"{"model":"p/demo"}"#);
    let c = read(&f, "OpenCode", None);
    let file = c
        .files
        .iter()
        .find(|m| m.path.ends_with("opencode.jsonc"))
        .unwrap();
    assert!(
        c.entries(file)
            .any(|i| i.name == "model" && declaration(i).state == declaration::State::Selected)
    );
}

#[test]
fn damaged_jsonc_keeps_container_context_across_a_commented_key() {
    for raw in [
        "{\n  // \"API_KEY\": {\n    \"a\": \"firstValue\"\n  }\n  \"next\": 1\n}",
        "{\n  // \"credentials\": [\n    \"firstValue\",\n    secondValue\n  ]\n  \"next\": 1\n}",
    ] {
        let values = if raw.contains("secondValue") {
            &["firstValue", "secondValue"][..]
        } else {
            &["firstValue"][..]
        };
        check_secrets("OpenCode", OC, raw, values, false);
    }
}

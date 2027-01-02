use super::*;

#[test]
fn all_previously_masked_fixture_values_stay_hidden() {
    for (case, path, key, value) in [
        (
            "kimi",
            ".kimi-code/config.toml",
            "api_key",
            "fixture-private-key",
        ),
        (
            "opencode",
            ".config/opencode/opencode.jsonc",
            "token",
            "fixture-private-key",
        ),
        (
            "zcode",
            ".zcode/cli/config.json",
            "token",
            "fixture-private-key",
        ),
        (
            "zcode",
            ".zcode/v2/provider_config.json",
            "apiKey",
            "fixture-private-key",
        ),
        (
            "zcode",
            ".zcode/cli/plugins/cache/zcode-plugins-official/pdf/1.0.0/.mcp.json",
            "API_KEY",
            "fixture-private-key",
        ),
        ("openclaw", OW, "token", "fixture-private-key"),
        (
            "openclaw",
            ".openclaw/extensions/pack/.mcp.json",
            "TOKEN",
            "fixture-private-key",
        ),
        (
            "antigravity",
            ".gemini/antigravity-cli/settings.json",
            "token",
            "fixture-private-key",
        ),
    ] {
        let f = Fixture::new();
        cases::prepare(&f, case);
        let scan = layerglass_core::scan(&f.roots);
        let file = scan
            .report()
            .files
            .iter()
            .find(|m| m.path == format!("~/{path}"))
            .unwrap();
        let view = scan.read_file(&file.id).unwrap();
        assert!(view.text.contains(key));
        assert!(view.text.contains("••••••••"));
        assert!(
            search(&scan, key)
                .iter()
                .any(|hit| hit.file == file.id && !hit.text.contains(value))
        );
        assert!(
            !serde_json::to_string(scan.report())
                .unwrap()
                .contains(value)
        );
        assert!(!view.text.contains(value));
        assert!(revealed(&scan, file).iter().any(|s| s == value), "{path}");
    }
}

#[test]
fn jsonc_comments_numbers_and_broken_context() {
    for (raw, values, bad) in [
        (
            "{ // token: \"commentValue\"\n/* text\n password: \"blockValue\"\n*/ \"password\": 12345678,}",
            vec!["commentValue", "blockValue", "12345678"],
            None,
        ),
        (
            "{\n  \"credentials\": { // see } \"\n    \"a\": \"xyz\"\n  \"b\": 1\n}\n}",
            vec!["//", "see", "xyz", "1"],
            Some((4, 3)),
        ),
        (
            "{\"token\":\"bodyValue\"}\n/* token: \"lostEnd\"",
            vec!["bodyValue", "lostEnd"],
            Some((2, 1)),
        ),
    ] {
        let f = Fixture::new();
        f.home(OC, raw);
        let c = read(&f, "OpenCode", None);
        let file = &c.files[0];
        assert_eq!(file.lang, Lang::Jsonc);
        assert_eq!(file.error.map(|e| (e.line, e.column)), bad);
        let v = c.scan.read_file(&file.id).unwrap();
        assert_eq!(
            v.marks
                .iter()
                .find(|m| m.kind == MarkKind::Error)
                .map(|m| (m.line, m.start + 1)),
            bad
        );
        let unique: Vec<_> = values
            .iter()
            .copied()
            .filter(|v| !matches!(*v, "1" | "//" | "see"))
            .collect();
        hidden(&c.scan, file, &unique);
        assert_eq!(revealed(&c.scan, file), values);
    }
}

#[test]
fn original_json5_keeps_comments_lines_and_decoded_secrets() {
    let f = Fixture::new();
    f.home(OW,"{ // token: 'perComment'\n apiKey:'x', credentials:{a:'y'},\n desc:'a\\\nb',\n gateway:{port:0x1f90}, extra:'\\x42earer decodedSecret123456',\n}");
    let c = read(&f, "OpenClaw", None);
    let file = &c.files[0];
    assert_eq!(file.lang, Lang::Json5);
    assert_eq!(file.lines, 6);
    let v = c.scan.read_file(&file.id).unwrap();
    assert!(v.text.contains("// token:") && v.text.contains("'a\\\nb'"));
    assert!(
        v.tokens
            .iter()
            .any(|t| t.kind == TokenKind::Number && t.line == 5)
    );
    assert!(!v.text.contains("'x'") && !v.text.contains("'y'"));
    hidden(&c.scan, file, &["perComment", "decodedSecret123456"]);
    assert_eq!(
        revealed(&c.scan, file),
        ["perComment", "x", "y", "\\x42earer decodedSecret123456"]
    );
}

#[test]
fn damaged_files_mask_values_in_text_preview_and_search() {
    let yaml =
        "password: firstValue\ncredentials:\n  a: nestedValue\n# token: commentValue\nbad: [";
    for (tool, path, raw) in [
        (
            "ZCode",
            ".zcode/cli/config.json",
            "{\"password\":\"firstValue\",\"credentials\":{\"a\":\"nestedValue\"},\"bad\":}",
        ),
        (
            "OpenCode",
            OC,
            "{\"password\":\"firstValue\",\"credentials\":{ // } token: commentValue\n\"a\":\"nestedValue\"},\"bad\":}",
        ),
        (
            "Kimi Code",
            ".kimi-code/config.toml",
            "password='firstValue'\ncredentials={a='nestedValue'}\n# token: commentValue\n[",
        ),
        ("Claude Code", "sample.yaml", yaml),
        (
            "ZCode",
            ".zcode/agents/example.md",
            &format!(
                "---\n{yaml}\ndescription: Usage: Read the instructions first\n---\n[File](other.md)\n@other.md"
            ),
        ),
    ] {
        let f = Fixture::new();
        if path.ends_with("yaml") {
            f.home(".claude/CLAUDE.md", "@~/sample.yaml");
        }
        f.home(path, &format!("{raw}\n{}", " ".repeat(18000)));
        let c = read(&f, tool, None);
        let file = c
            .files
            .iter()
            .find(|m| m.path.ends_with(path))
            .unwrap_or_else(|| panic!("{path}"));
        let view = c
            .scan
            .read_file_for_tool(
                &file.id,
                Some(
                    c.scan
                        .report()
                        .tools
                        .iter()
                        .find(|t| layerglass_core::tool_name(t.id) == tool)
                        .unwrap()
                        .id,
                ),
            )
            .unwrap();
        assert_eq!(view.state, FileState::Text, "{path}");
        assert!(
            c.scan
                .file_preview(&file.id)
                .unwrap()
                .unwrap()
                .contains("password")
        );
        assert!(!search(&c.scan, "password").is_empty());
        hidden(
            &c.scan,
            file,
            &["firstValue", "nestedValue", "commentValue"],
        );
        if file.lang == Lang::Markdown {
            assert!(file.error.is_none());
            assert!(view.text.contains("Usage: Read the instructions first"));
            assert!(
                view.marks
                    .iter()
                    .all(|m| !matches!(m.kind, MarkKind::Error | MarkKind::Import))
            );
            assert_eq!(
                view.marks
                    .iter()
                    .filter(|m| m.kind == MarkKind::Missing)
                    .count(),
                1
            );
            assert!(
                issues(&c.scan, file)
                    .iter()
                    .all(|d| d.source.item.is_some())
            );
        } else {
            assert!(file.error.is_some());
            let problems = issues(&c.scan, file);
            assert_eq!(problems.len(), 1, "{path}: {problems:?}");
            assert!(matches!(
                problems[0].reason,
                DiagnosticReason::Syntax { .. }
            ));
        }
    }
}

#[test]
fn json5_numeric_secret_ends_before_the_next_field() {
    let f = Fixture::new();
    f.home(
        OW,
        "{\n password: 12345678, apiKey: 'x', credentials: {a:'x'}, public: 'visible'\n}",
    );
    let c = read(&f, "OpenClaw", None);
    let file = &c.files[0];
    assert_eq!(revealed(&c.scan, file), ["12345678", "x", "x"]);
    assert!(
        c.scan
            .read_file(&file.id)
            .unwrap()
            .text
            .contains("public: 'visible'")
    );
}

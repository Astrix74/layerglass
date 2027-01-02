#![cfg(unix)]
#![allow(clippy::disallowed_methods)]
#[path = "../tool_reports/cases.rs"]
mod cases;

use crate::fixtures::Fixture;
use crate::reported::{declaration, read};
use layerglass_core::{
    Error, PreviewDirectory, Scan,
    model::{declaration::Reason, *},
    rules,
};

const OC: &str = ".config/opencode/opencode.json";
const PLIST: &str = "Library/Managed Preferences/ai.opencode.managed.plist";
const OW: &str = ".openclaw/openclaw.json";

fn search(scan: &Scan, word: &str) -> Vec<TextHit> {
    let selected: Vec<_> = scan
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .map(|s| s.id.clone())
        .collect();
    scan.search_text_until(&selected, &[word.into()], None, || false)
        .hits
}

fn issues(scan: &Scan, file: &FileMeta) -> Vec<ConfigurationDiagnostic> {
    rules::setup_diagnostics(scan.report(), &[])
        .into_iter()
        .flat_map(|d| d.diagnostics)
        .filter(|d| d.source.file == file.id)
        .collect()
}

fn hidden(scan: &Scan, file: &FileMeta, expected: &[&str]) {
    let view = scan.read_file(&file.id).unwrap();
    let report = serde_json::to_string(scan.report()).unwrap();
    let preview = scan.file_preview(&file.id).unwrap().unwrap_or_default();
    for s in expected {
        assert!(!view.text.contains(s), "{s:?} in {}", file.path);
        assert!(!preview.contains(s));
        assert!(!report.contains(s), "{s} in report");
        assert!(
            search(scan, s).iter().all(|hit| hit.file != file.id),
            "{s} in search"
        );
    }
}

fn revealed(scan: &Scan, file: &FileMeta) -> Vec<String> {
    let v = scan.read_file(&file.id).unwrap();
    let indices: Vec<_> = v.marks.iter().filter_map(|m| m.secret).collect();
    assert_eq!(indices, (0..file.secrets).collect::<Vec<_>>());
    indices
        .into_iter()
        .map(|i| scan.reveal_secret(&file.id, i, &v.revision).unwrap())
        .collect()
}

#[path = "registered_files/recovery.rs"]
mod recovery;
#[path = "registered_files/secrets.rs"]
mod secrets;

#[test]
fn five_tools_show_syntax_errors_and_reveal_values() {
    for (tool, path, lang) in [
        ("OpenCode", OC, Lang::Jsonc),
        ("ZCode", ".zcode/cli/config.json", Lang::Json),
        ("Kimi Code", ".kimi-code/config.toml", Lang::Toml),
        (
            "OpenClaw",
            ".openclaw/extensions/pack/.mcp.json",
            Lang::Json,
        ),
        (
            "Antigravity CLI",
            ".gemini/config/mcp_config.json",
            Lang::Jsonc,
        ),
    ] {
        let f = Fixture::new();
        if tool == "OpenClaw" {
            f.home(OW, "{}");
            f.home(
                ".openclaw/extensions/pack/.claude-plugin/plugin.json",
                r#"{"name":"pack"}"#,
            );
        }
        f.home(
            path,
            if lang == Lang::Toml {
                "password='oneValue'\n?"
            } else {
                "{\"password\":\"oneValue\",\n?"
            },
        );
        let c = read(&f, tool, None);
        let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
        assert_eq!(file.lang, lang, "{tool}");
        let view = c.scan.read_file(&file.id).unwrap();
        assert!(view.tokens.iter().any(|t| t.kind == TokenKind::Key));
        let column = if lang == Lang::Toml { 2 } else { 1 };
        assert!(
            view.marks
                .iter()
                .any(|m| m.kind == MarkKind::Error && m.line == 2 && m.start + 1 == column),
            "{tool}: {:?} {:?}",
            file.error,
            view.marks
        );
        assert_eq!(revealed(&c.scan, file), ["oneValue"]);
        let issues = issues(&c.scan, file);
        assert_eq!(issues.len(), 1, "{tool} {issues:?}");
        assert!(
            matches!(issues[0].reason, DiagnosticReason::Syntax{error} if error.line==2&&error.column==column)
        );
        assert_eq!(issues[0].state, DiagnosticState::Problem);
    }
}

#[test]
fn invalid_plist_and_json5_never_have_searchable_text() {
    for (tool, path, state) in [
        ("OpenCode", PLIST, FileState::InvalidPlist),
        ("OpenClaw", OW, FileState::Unreadable),
    ] {
        let f = Fixture::new();
        if path == PLIST {
            f.system(path, "<plist>privateNeedle");
        } else {
            f.home(path, "{bad:'privateNeedle'");
        }
        let c = read(&f, tool, None);
        let file = &c.files[0];
        let view = c.scan.read_file(&file.id).unwrap();
        assert_eq!(view.state, state);
        assert!(view.text.is_empty());
        assert_eq!(file.error.is_none(), path == PLIST);
        assert!(search(&c.scan, "privateNeedle").is_empty());
        assert!(
            c.entries(file)
                .any(|i| declaration(i).reason == Reason::Malformed)
        );
        let problems = issues(&c.scan, file);
        assert_eq!(problems.len(), 1, "{tool} {problems:?}");
        if path == PLIST {
            assert!(matches!(problems[0].reason, DiagnosticReason::InvalidPlist));
        } else {
            assert_eq!(
                problems[0].reason,
                DiagnosticReason::Syntax {
                    error: file.error.unwrap()
                }
            );
            assert_eq!(problems[0].state, DiagnosticState::Problem);
        }
    }
}

#[test]
fn a_plist_over_the_reading_limit_never_shows_its_original_text() {
    let mut nested = plist::Value::String("privateNeedle".to_owned());
    for _ in 0..101 {
        nested = plist::Value::Dictionary([("nested".to_owned(), nested)].into_iter().collect());
    }
    let (mut deep_xml, mut deep_binary) = (Vec::new(), Vec::new());
    nested.to_writer_xml(&mut deep_xml).unwrap();
    nested.to_writer_binary(&mut deep_binary).unwrap();
    let large_xml = format!(
        "<plist><dict><key>note</key><string>privateNeedle</string></dict></plist>{}",
        " ".repeat(5 * 1024 * 1024)
    );
    for (tool, path) in [
        (
            "Claude Code",
            "Library/Managed Preferences/com.anthropic.claudecode.plist",
        ),
        ("OpenCode", PLIST),
    ] {
        for bytes in [&deep_xml, &deep_binary, large_xml.as_bytes()] {
            let f = Fixture::new();
            std::fs::write(f.system(path, ""), bytes).unwrap();
            let c = read(&f, tool, None);
            let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
            assert_eq!(file.origin, FileOrigin::Plist, "{tool}");
            assert_eq!(file.state, FileState::TooLarge, "{tool}");
            let problems = issues(&c.scan, file);
            assert_eq!(problems.len(), 1, "{tool} {problems:?}");
            assert_eq!(problems[0].reason, DiagnosticReason::Limit);
            hidden(&c.scan, file, &["privateNeedle"]);
            assert!(c.scan.read_file(&file.id).unwrap().text.is_empty());
            for reveal in [false, true] {
                assert!(
                    matches!(
                        c.scan.file_page(&file.id, 0, reveal),
                        Err(Error::NotText { .. })
                    ),
                    "{tool}"
                );
            }
        }
    }
}

#[test]
fn a_binary_plist_without_an_early_nul_is_still_not_text() {
    let mut bytes = Vec::new();
    plist::Value::Data(b"apiKey\nprivateNeedle\n".repeat(1200))
        .to_writer_binary(&mut bytes)
        .unwrap();
    assert!(!bytes[..8192].contains(&0) && std::str::from_utf8(&bytes).is_ok());
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "@notes.plist\n");
    f.bytes(".claude/notes.plist", &bytes);
    let c = read(&f, "Claude Code", None);
    let report = c.scan.report();
    let file = report
        .files
        .iter()
        .find(|m| m.path.ends_with("notes.plist"));
    let file = file.unwrap();
    assert_eq!(file.state, FileState::Binary);
    hidden(&c.scan, file, &["privateNeedle"]);
}

#[test]
fn broken_json5_reports_only_the_position_and_code() {
    let f = Fixture::new();
    let text = format!(
        "{{token:'inventedSecret',\n  name:'中文😀' privateNeedle:1}}{}",
        " ".repeat(20_000)
    );
    f.home(OW, &text);
    let c = read(&f, "OpenClaw", None);
    let file = &c.files[0];
    assert_eq!(
        file.error,
        Some(ParseError {
            line: 2,
            column: 15,
            code: ParseErrorCode::ExpectedCommaOrBrace
        })
    );
    assert_eq!(
        (file.state, file.lines, file.secrets),
        (FileState::Unreadable, 0, 0)
    );
    assert_eq!(file.bytes as usize, text.len());
    let view = c.scan.read_file(&file.id).unwrap();
    assert!(view.text.is_empty() && view.marks.is_empty() && view.tokens.is_empty());
    assert!(c.scan.file_preview(&file.id).unwrap().is_none());
    hidden(
        &c.scan,
        file,
        &["inventedSecret", "privateNeedle", "中文😀"],
    );
}

#[test]
fn empty_and_comment_only_json5_point_to_the_end() {
    for (text, line, column) in [("", 1, 1), ("// hello\n/*中😀*/\n", 2, 8)] {
        let f = Fixture::new();
        f.home(OW, text);
        let c = read(&f, "OpenClaw", None);
        let file = &c.files[0];
        assert_eq!(
            file.error,
            Some(ParseError {
                line,
                column,
                code: ParseErrorCode::Empty
            })
        );
        assert!(c.blocked(file));
    }
}

#[test]
fn json5_error_belongs_to_the_included_file() {
    let f = Fixture::new();
    f.home(OW, "{$include:'broken.json5'}");
    f.home(
        ".openclaw/broken.json5",
        "{\n  port:1\n  host:'privateNeedle'}",
    );
    let c = read(&f, "OpenClaw", None);
    let main = c.files.iter().find(|m| m.path.ends_with(OW)).unwrap();
    assert!(main.error.is_none());
    let file = c.files.iter().find(|m| m.name == "broken.json5").unwrap();
    assert_eq!(
        file.error,
        Some(ParseError {
            line: 3,
            column: 3,
            code: ParseErrorCode::ExpectedCommaOrBrace
        })
    );
    assert!(c.blocked(file));
    hidden(&c.scan, file, &["privateNeedle"]);
}

#[test]
fn broken_json5_resource_never_returns_a_page() {
    let f = Fixture::new();
    f.home(
        ".openclaw/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: example\n---\n",
    );
    f.home(
        ".openclaw/skills/demo/broken.json5",
        "{token:'privateNeedle'",
    );
    f.home(".openclaw/skills/demo/valid.json5", "{token:'validSecret'}");
    let c = read(&f, "OpenClaw", None);
    let item = c.items.iter().find(|i| i.name == "demo").unwrap();
    let folder = declaration(item).contents.as_ref().unwrap();
    let page = c.scan.directory_page(&folder.id, 0).unwrap();
    let file = |name: &str| &page.rows.iter().find(|r| r.name == name).unwrap().id;
    for reveal in [false, true] {
        assert!(
            matches!(
                c.scan.file_page(file("broken.json5"), 0, reveal),
                Err(Error::NotText { .. })
            ),
            "reveal={reveal}"
        );
        let valid = c.scan.file_page(file("valid.json5"), 0, reveal).unwrap();
        assert_eq!(valid.text.contains("validSecret"), reveal);
    }
}

#[test]
fn unreadable_configuration_is_incomplete() {
    let f = Fixture::new();
    f.bytes(OC, &[0xff, 0, 0xf0]);
    let c = read(&f, "OpenCode", None);
    assert!(
        c.entries(&c.files[0])
            .any(|i| declaration(i).reason == Reason::IncompleteSource)
    );
}

#[test]
fn binary_and_xml_plists_have_identical_text_and_line_numbers() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>model</key><string>known</string><key>apiKey</key><string>privateValue</string></dict></plist>"#;
    let mut bytes = Vec::new();
    plist::Value::from_reader_xml(xml.as_bytes())
        .unwrap()
        .to_writer_binary(&mut bytes)
        .unwrap();
    let results = [xml.as_bytes(), bytes.as_slice()].map(|raw| {
        let f = Fixture::new();
        std::fs::write(f.system(PLIST, ""), raw).unwrap();
        let c = read(&f, "OpenCode", None);
        let file = &c.files[0];
        assert!(matches!(file.origin, FileOrigin::Plist));
        assert_eq!(file.lang, Lang::Json);
        let v = c.scan.read_file(&file.id).unwrap();
        assert_eq!(revealed(&c.scan, file), ["privateValue"]);
        assert!(v.text.lines().nth(2).unwrap().contains("known"));
        let items = c
            .entries(file)
            .map(|i| {
                (
                    i.name.clone(),
                    i.lines.map(|l| l.from),
                    declaration(i).reason,
                )
            })
            .collect::<Vec<_>>();
        assert!(
            items.iter().any(|(_, line, _)| *line == Some(3)),
            "{items:?}"
        );
        (v.text, items)
    });
    assert_eq!(results[0], results[1]);
}

#[test]
fn preview_and_cached_search_recheck_links_and_grants() {
    for link in [false, true] {
        let f = Fixture::new();
        let path = f.home(
            "project/opencode.json",
            &format!(
                "{{\"token\":\"secretValue\",\"model\":\"visibleNeedle\"}}{}",
                " ".repeat(20000)
            ),
        );
        let p = PreviewDirectory::open(&f.path("project"), &f.roots).unwrap();
        let c = read(&f, "OpenCode", Some(&p));
        let file = c
            .files
            .iter()
            .find(|m| m.path.ends_with("project/opencode.json"))
            .unwrap();
        assert!(
            c.scan
                .file_preview(&file.id)
                .unwrap()
                .unwrap()
                .contains("visibleNeedle")
        );
        assert_eq!(revealed(&c.scan, file), ["secretValue"]);
        assert!(!search(&c.scan, "visibleNeedle").is_empty());
        if link {
            std::fs::hard_link(path, f.path("other")).unwrap();
        } else {
            drop(p);
        }
        assert!(c.scan.read_file(&file.id).is_err());
        assert!(c.scan.file_preview(&file.id).is_err());
        assert!(search(&c.scan, "visibleNeedle").is_empty());
        assert!(c.scan.reveal_secret(&file.id, 0, &file.revision).is_err());
    }
}

#[test]
fn overridden_files_report_syntax_without_changing_declarations() {
    let f = Fixture::new();
    cases::prepare(&f, "zcode");
    let c = read(&f, "ZCode", None);
    let file = c
        .files
        .iter()
        .find(|m| m.path == "~/.agents/mcp.json")
        .unwrap();
    assert_eq!(c.first(file).state, declaration::State::Overridden);
    let notes = issues(&c.scan, file);
    assert_eq!(notes.len(), 1);
    assert!(matches!(notes[0].reason, DiagnosticReason::Syntax { .. }));
    assert_eq!(notes[0].state, DiagnosticState::Inactive);
}

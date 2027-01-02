use crate::fixtures::Fixture;
use crate::reported::{Reported, declaration, read};
use layerglass_core::{
    PreviewDirectory,
    model::{ConfigDomain, Item, KindId, MarkKind, declaration::Category},
    setting_sentence,
};

const OC: &str = ".config/opencode/opencode.json";
const KIMI: &str = ".kimi-code/config.toml";
const OW: &str = ".openclaw/openclaw.json";

fn check(c: &Reported, i: &Item, from: u32, to: u32) {
    assert_eq!(
        i.lines.map(|l| (l.from, l.to)),
        Some((from, to)),
        "{}",
        i.name
    );
    let view = c
        .scan
        .read_file_for_tool(&i.file, Some(declaration(i).tool))
        .unwrap();
    let marks: Vec<_> = view
        .marks
        .iter()
        .filter(|m| m.item.as_ref() == Some(&i.id))
        .collect();
    if matches!(
        declaration(i).category,
        Category::Settings | Category::Models
    ) {
        assert!(
            marks.iter().all(|m| m.kind == MarkKind::Key),
            "{} {marks:?}",
            i.name
        );
    } else {
        assert!(
            marks
                .iter()
                .any(|m| m.kind == MarkKind::Defines && m.line == from && m.defines.is_some()),
            "{} {marks:?}",
            i.name
        );
        if declaration(i).category == Category::Mcp {
            assert_eq!(marks[0].defines, Some(KindId::Mcp));
        }
    }
}

fn named<'a>(c: &'a Reported, name: &str) -> &'a Item {
    c.items.iter().find(|i| i.name == name).unwrap_or_else(|| {
        panic!(
            "{name} {:?}",
            c.items.iter().map(|i| &i.name).collect::<Vec<_>>()
        )
    })
}

#[test]
fn configs_keep_their_metadata_after_large_instructions() {
    let f = Fixture::new();
    let large = "x".repeat(2 * 1024 * 1024);
    f.home(".config/opencode/AGENTS.md", &large);
    f.home(".claude/CLAUDE.md", &large);
    f.home("AGENTS.md", "another");
    f.home(
        "repo/opencode.json",
        r#"{
"token":"privateValue",
"mcp":{"servers":{"demo":{"type":"local","command":["check"]}}}}"#,
    );
    f.home("repo/opencode.jsonc", "{\n\"token\":\"otherValue\",\n?");
    let p = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&p));
    for path in ["~/repo/opencode.json", "~/repo/opencode.jsonc"] {
        let file = c.files.iter().find(|m| m.path == path).unwrap();
        assert_eq!(file.lines, 3, "{}", file.path);
        assert_eq!(file.secrets, 1);
        assert_eq!(
            file.error.as_ref().map(|e| e.line),
            file.path.ends_with("jsonc").then_some(3)
        );
    }
    check(&c, named(&c, "demo"), 3, 3);
}

#[test]
fn five_tools_explain_the_setting_keys_in_their_files() {
    for (tool, path, text, domain, expected) in [
        (
            "Kimi Code",
            ".kimi-code/config.toml",
            "default_model = \"m\"\nmadeUp = 1\n[thinking]\nenabled = true\n",
            ConfigDomain::Config,
            vec![
                (1, Some("default_model"), true),
                (2, None, true),
                (4, Some("thinking.enabled"), true),
            ],
        ),
        (
            "OpenCode",
            OC,
            "{\n\"model\":\"a/b\",\n\"watcher\":{\n\"ignore\":[]},\n\"madeUp\":1}",
            ConfigDomain::Config,
            vec![
                (2, Some("model"), true),
                (4, Some("watcher.ignore"), true),
                (5, None, true),
            ],
        ),
        (
            "OpenCode",
            ".config/opencode/cli.json",
            "{\n\"scroll\":{\n\"speed\":3}}",
            ConfigDomain::Terminal,
            vec![(3, Some("scroll.speed"), true)],
        ),
        (
            "ZCode",
            ".zcode/cli/config.json",
            "{\n\"model\":{\n\"main\":\"m\"},\n\"madeUp\":1}",
            ConfigDomain::Config,
            vec![
                (2, Some("model"), false),
                (3, Some("model.main"), true),
                (4, None, true),
            ],
        ),
        (
            "OpenClaw",
            OW,
            "{\n// Comment\ngateway:{\nport:1,\nauth:{\nmode:'token'}}}",
            ConfigDomain::Config,
            vec![
                (4, Some("gateway.port"), true),
                (6, Some("gateway.auth.mode"), true),
            ],
        ),
        (
            "OpenClaw",
            ".openclaw/agents/main/agent/settings.json",
            "{\n\"transport\":\"sse\",\n\"retry\":{\"provider\":{\n\"maxRetries\":1}},\n\"theme\":\"x\"}",
            ConfigDomain::Agent,
            vec![
                (2, Some("transport"), true),
                (4, Some("retry.provider.maxRetries"), true),
                (5, None, true),
            ],
        ),
        (
            "Antigravity CLI",
            ".gemini/antigravity-cli/settings.json",
            "{\n\"sandboxProxy\":{\"http\":{\n\"address\":\"a\"}},\n\"madeUp\":1}",
            ConfigDomain::Config,
            vec![
                (2, Some("sandboxProxy.http"), false),
                (3, Some("sandboxProxy.http.address"), true),
                (4, None, true),
            ],
        ),
    ] {
        let f = Fixture::new();
        f.home(path, text);
        let c = read(&f, tool, None);
        let id = c.items[0].file.clone();
        let of = declaration(&c.items[0]).tool;
        let view = c.scan.read_file_for_tool(&id, Some(of)).unwrap();
        let marks: Vec<_> = view
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Key)
            .collect();
        let found: Vec<_> = marks
            .iter()
            .map(|m| (m.line, m.key.as_deref(), m.item.is_some()))
            .collect();
        assert_eq!(found, expected, "{tool} {path}");
        for mark in marks {
            let sentence = mark
                .key
                .as_deref()
                .and_then(|key| setting_sentence(of, domain, key));
            assert_eq!(mark.note.as_ref(), sentence, "{tool} {:?}", mark.key);
            assert_eq!(mark.note.is_some(), mark.key.is_some(), "{tool}");
        }
    }
}

#[test]
fn five_tools_link_servers_by_their_written_keys() {
    for (tool, path, group, end) in [
        (
            "Kimi Code",
            ".kimi-code/mcp.json",
            r#"{"mcpServers":{"#,
            "}}",
        ),
        ("OpenCode", OC, r#"{"mcp":{"servers":{"#, "}}}"),
        (
            "ZCode",
            ".zcode/cli/config.json",
            r#"{"mcp":{"servers":{"#,
            "}}}",
        ),
        ("OpenClaw", OW, r#"{"mcp":{"servers":{"#, "}}}"),
        (
            "Antigravity CLI",
            ".gemini/config/mcp_config.json",
            r#"{"mcpServers":{"#,
            "}}",
        ),
    ] {
        let f = Fixture::new();
        let command = if path == OC {
            r#""type":"local","command":["check"]"#
        } else {
            r#""command":"check""#
        };
        f.home(
            path,
            &format!("{group}\n\"0\":{{\n{command}\n}},\n\"a.b/c~ 中文\":{{\n{command}\n}}{end}"),
        );
        let c = read(&f, tool, None);
        let servers: Vec<_> = c
            .items
            .iter()
            .filter(|i| declaration(i).category == Category::Mcp)
            .collect();
        assert_eq!(servers.len(), 2, "{tool}");
        check(&c, named(&c, "0"), 2, 4);
        check(&c, servers.iter().find(|i| i.name != "0").unwrap(), 5, 7);
    }
}

#[test]
fn kimi_uses_the_last_spelling_and_locates_invalid_hook_fields() {
    for keys in [
        "\ndefaultModel='last'",
        "defaultModel='first'\ndefault_model='last'",
        "default_model='first'\ndefaultModel='last'",
    ] {
        let f = Fixture::new();
        f.home(
            KIMI,
            &format!(
                "{keys}
[[hooks]]
event='Stop'
command='a'
[[hooks]]
event='PreToolUse'
command=1
[[hooks]]
event='PostToolUse'
command='c'"
            ),
        );
        let c = read(&f, "Kimi Code", None);
        check(&c, named(&c, "default_model"), 2, 2);
        check(&c, named(&c, "PreToolUse"), 8, 8);
        check(&c, named(&c, "PostToolUse"), 9, 11);
    }
}

#[test]
fn kimi_plugin_hooks_and_prefixed_servers_have_separate_targets() {
    let f = Fixture::new();
    let root = f.path(".kimi-code/plugins/managed/notes");
    f.home(
        ".kimi-code/plugins/installed.json",
        &serde_json::json!({"plugins":[{"id":"notes","root":root,"enabled":true}]}).to_string(),
    );
    f.home(
        ".kimi-code/plugins/managed/notes/kimi.plugin.json",
        r#"{"name":"notes","version":"1.0.0","hooks":[
{"event":"Stop","command":"a"},
{"event":"Stop","command":"b"},
{"event":"Stop","command":"c"}],"mcpServers":{
"lint":{"command":"check"}}}"#,
    );
    let c = read(&f, "Kimi Code", None);
    let hooks: Vec<_> = c
        .items
        .iter()
        .filter(|i| declaration(i).category == Category::Hooks)
        .collect();
    assert_eq!(hooks.len(), 3);
    for (hook, line) in hooks.into_iter().zip(2..=4) {
        check(&c, hook, line, line);
    }
    check(&c, named(&c, "plugin-notes:lint"), 5, 5);
}

#[test]
fn openclaw_uses_each_files_own_path_even_inside_lists() {
    let f = Fixture::new();
    f.home(
        OW,
        "{$include:'base.json5',
mcp:{servers:{
demo:{enabled:false}}},skills:{load:{extraDirs:[
'~/first',
{$include:'second.json5'}]}}}",
    );
    f.home(
        ".openclaw/base.json5",
        "{mcp:{servers:{\ndemo:{command:'check'}}}}",
    );
    f.home(".openclaw/second.json5", "\n\n\n\n\n'~/second'");
    let c = read(&f, "OpenClaw", None);
    check(&c, named(&c, "skills.load.extraDirs"), 3, 5);
    for (path, name, line) in [
        (OW, "demo", 3),
        ("base.json5", "demo", 2),
        (OW, "skills.load.extraDirs.$include", 5),
    ] {
        let file = c.files.iter().find(|m| m.path.ends_with(path)).unwrap();
        let item = c.entries(file).find(|i| i.name == name).unwrap();
        check(&c, item, line, line);
    }
}

#[test]
fn opencode_keeps_old_and_new_names_and_individual_list_items() {
    let f = Fixture::new();
    f.home(
        OC,
        concat!(
            "\u{feff}",
            r#"{
"small_model":"old",
"agents":{"title":{
"model":"new"}},
"instructions":[
42],"skills":{"urls":[
"./shared/skills"]}}"#
        ),
    );
    let c = read(&f, "OpenCode", None);
    check(&c, named(&c, "title"), 3, 4);
    for (name, line) in [
        ("small_model", 2),
        ("instructions", 6),
        ("./shared/skills", 7),
    ] {
        check(&c, named(&c, name), line, line);
    }
}

#[test]
fn large_jsonc_points_to_the_last_duplicate() {
    let f = Fixture::new();
    let padding = " ".repeat(512 * 1024);
    let entries = r#""mcp":{"servers":{"demo":{},
"demo":{"type":"local","command":["check"]}}}}"#;
    f.home(OC, &format!("{{/*{padding}*/\n{entries}"));
    let c = read(&f, "OpenCode", None);
    check(&c, named(&c, "demo"), 3, 3);
}

#[test]
fn zcode_points_to_the_invalid_element() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        "{\"skills\":{\"roots\":[\n\"~/first\",\n42]}}",
    );
    let c = read(&f, "ZCode", None);
    check(&c, named(&c, "skills.roots"), 3, 3);
}

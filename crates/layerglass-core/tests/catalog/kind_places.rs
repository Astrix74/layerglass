//! Checks the list of kinds and hints for empty kinds. Each tool always lists the kinds it
//! supports. Content placed at a suggested location should appear under the corresponding kind.

use crate::fixtures::Fixture;
use layerglass_core::model::{Kind, KindId, Tool, ToolId};
use layerglass_core::{
    CheckedPlace, KindPlace, NoPreferences, PreviewDirectory, checked_places, item_docs, kind_info,
    kind_place, scan_with_preview, tool_name,
};
use std::sync::Arc;

/// All kinds in sidebar order. Each tool supports a subset.
const KINDS: [KindId; 20] = [
    KindId::ClaudeMd,
    KindId::CodexInstructions,
    KindId::CodexMemories,
    KindId::OutputStyles,
    KindId::Skills,
    KindId::CodexSkills,
    KindId::CodeIntelligence,
    KindId::Mcp,
    KindId::CodexMcp,
    KindId::Subagents,
    KindId::CodexSubagents,
    KindId::Workflows,
    KindId::Messaging,
    KindId::CodexPlugins,
    KindId::Hooks,
    KindId::CodexHooks,
    KindId::Plugins,
    KindId::CodexRules,
    KindId::Settings,
    KindId::CodexConfig,
];

fn docs_site(tool: ToolId) -> &'static str {
    match tool_name(tool) {
        "Claude Code" => "https://code.claude.com/docs/",
        "Codex" => "https://learn.chatgpt.com/docs/",
        "Kimi Code" => "https://moonshotai.github.io/kimi-code/",
        "OpenCode" => "https://opencode.ai/docs/",
        "ZCode" => "https://zcode.z.ai/",
        "OpenClaw" => "https://docs.openclaw.ai/",
        "Antigravity CLI" => "https://antigravity.google/docs/",
        name => panic!("no documentation site registered for {name}"),
    }
}

/// Hook syntax shared by Claude Code and Codex.
const HOOKS: &str = r#"{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}"#;

/// Minimal content to write at a given location.
fn sample(tool: ToolId, kind: KindId, place: &KindPlace) -> String {
    let Some(key) = &place.key else {
        return match place.path.rsplit('.').next().unwrap() {
            "md" => "---\nname: sample\ndescription: sample\n---\nbody".into(),
            "json" if kind == KindId::Plugins && place.path.ends_with("installed.json") => {
                r#"{"plugins":[{"id":"sample","root":"/sample","enabled":true}]}"#.into()
            }
            "json" if kind == KindId::Hooks => {
                r#"{"sample":{"Stop":[{"type":"command","command":"check"}]}}"#.into()
            }
            "json" if kind == KindId::Plugins => r#"{"name":"sample"}"#.into(),
            "json" if kind == KindId::CodexHooks => nested("hooks", HOOKS),
            "json" => r#"{"model":"sample"}"#.into(),
            "js" if kind == KindId::Workflows => {
                "export const meta = { name: 'sample', description: 'sample' }\n".into()
            }
            "toml" if kind == KindId::CodexSubagents => {
                "name = \"sample\"\ndescription = \"sample\"\ndeveloper_instructions = \"x\"\n"
                    .into()
            }
            "toml" if kind == KindId::CodexConfig => "model = \"sample\"\n".into(),
            "rules" => "prefix_rule(pattern=[\"git\"], decision=\"allow\")\n".into(),
            "toml" => "default_model = \"sample\"\n".into(),
            _ => "export default {}\n".into(),
        };
    };
    match (kind, place.path.ends_with(".toml")) {
        (KindId::CodexMcp, _) => "[mcp_servers.sample]\ncommand = \"sample\"\n".into(),
        (KindId::CodexPlugins, _) => "[plugins.\"sample@market\"]\nenabled = true\n".into(),
        (KindId::Messaging, _) => nested(key, r#""accept""#),
        (KindId::Hooks, _) if tool_name(tool) == "Claude Code" => nested(key, HOOKS),
        (KindId::Plugins, _) if tool_name(tool) == "Claude Code" => {
            nested(key, r#"{"sample@market":true}"#)
        }
        (_, true) => "[[hooks]]\nevent = \"Stop\"\ncommand = \"check\"\n".into(),
        (KindId::Mcp, _) => {
            let server = if tool_name(tool) == "OpenCode" {
                r#"{"sample":{"type":"local","command":["sample"]}}"#
            } else {
                r#"{"sample":{"command":"sample"}}"#
            };
            nested(key, server)
        }
        (KindId::Hooks, _) => nested(
            key,
            r#"{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}"#,
        ),
        (KindId::Plugins, _) if tool_name(tool) == "ZCode" => {
            nested(key, r#"{"dirs":["./sample"]}"#)
        }
        (KindId::Plugins, _) => nested(key, r#"{"enabledPlugins":{"sample@market":true}}"#),
        (KindId::Subagents, _) => nested(key, r#"{"entries":{"sample":{"workspace":"~/sample"}}}"#),
        _ => panic!("no sample content for {kind:?}"),
    }
}

/// Converts a key such as `a.b` to nested JSON.
fn nested(key: &str, value: &str) -> String {
    key.rsplit('.').fold(value.to_owned(), |inner, part| {
        format!(r#"{{"{part}":{inner}}}"#)
    })
}

/// Scans the home folder and returns the results for one tool.
fn read(f: &Fixture, id: ToolId, preview: Option<&PreviewDirectory>) -> Tool {
    let scan = scan_with_preview(&f.roots, Arc::new(NoPreferences), preview, |_| {});
    let report = scan.report();
    report
        .tools
        .iter()
        .find(|tool| tool.id == id)
        .unwrap()
        .clone()
}

/// Whether a kind contains any items.
fn filled(kinds: &[Kind], id: KindId) -> bool {
    kinds
        .iter()
        .any(|kind| kind.id == id && !kind.items.is_empty())
}

#[test]
fn content_written_where_the_hint_says_appears_in_that_kind() {
    for tool in ToolId::supported() {
        for kind in KINDS {
            for in_project in [false, true] {
                let Some(place) = kind_place(tool, kind, in_project) else {
                    continue;
                };
                let f = Fixture::new();
                let home = tool.descriptor().unwrap().root;
                f.home(&format!("{home}/.keep"), "");
                let mut path = place
                    .path
                    .replace("<name>", "sample")
                    .replace("<global>", "~/.claude.json");
                if kind == KindId::CodexMemories {
                    path.push_str("/MEMORY.md");
                }
                let path = match path.strip_prefix("~/") {
                    Some(path) => path.to_owned(),
                    None if in_project => format!("repo/{path}"),
                    None => format!("{home}/{path}"),
                };
                f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
                if in_project && tool_name(tool) == "Codex" {
                    // Codex loads `.codex/` only in trusted projects.
                    let trust = format!(
                        "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
                        f.path("repo").display()
                    );
                    f.home(".codex/config.toml", &trust);
                }
                f.home(&path, &sample(tool, kind, &place));
                let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
                let read = read(&f, tool, in_project.then_some(&grant));
                let setup = &read.setups[0];
                let kinds = if in_project {
                    &setup.projects[0].kinds
                } else {
                    &setup.kinds
                };
                assert!(
                    filled(kinds, kind),
                    "{} didn't list {kind:?} from {path}",
                    tool_name(tool)
                );
                // Even when tools share a kind ID, the documentation button must open the page for
                // the correct tool.
                for (kind, item) in kinds
                    .iter()
                    .flat_map(|kind| kind.items.iter().map(|item| (kind.id, item)))
                {
                    let docs = item_docs(tool, item, kind)
                        .expect("every item should have a documentation page");
                    for link in [docs.en, docs.zh] {
                        assert!(
                            link.starts_with(docs_site(tool)),
                            "{} opened {link} for {kind:?}",
                            tool_name(tool)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_supported_kind_is_listed_in_a_fixed_order_even_when_empty() {
    for tool in ToolId::supported() {
        let f = Fixture::new();
        let home = tool.descriptor().unwrap().root;
        f.home(&format!("{home}/.keep"), "");
        let expected: Vec<_> = KINDS
            .into_iter()
            .filter(|&kind| kind_info(tool, kind).is_some())
            .collect();
        let listed: Vec<_> = read(&f, tool, None).setups[0]
            .kinds
            .iter()
            .map(|kind| kind.id)
            .collect();
        assert_eq!(listed, expected, "{}", tool_name(tool));
    }
}

#[test]
fn checked_places_start_with_the_settings_folder() {
    for tool in ToolId::supported() {
        let info = tool.descriptor().unwrap();
        let places = checked_places(tool);
        assert_eq!(
            places[0],
            CheckedPlace::Folder {
                path: format!("~/{}", info.root)
            }
        );
        assert_eq!(
            places.len(),
            2 + info.desktop.len() + info.brew.len() + info.npm.len()
        );
    }
}

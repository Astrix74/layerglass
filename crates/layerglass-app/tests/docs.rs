//! Checks that the app allows every link offered by a documentation button and blocks addresses
//! read from configuration.

mod test_mac;

use layerglass_app::{is_docs_link, item_docs};
use layerglass_core::model::{KindId, ToolId};
use layerglass_core::{all_files_docs, kind_docs, kind_info, kind_place};
use test_mac::Mac;

#[test]
fn only_official_pages_are_docs_links() {
    for url in [
        "https://code.claude.com/docs/en/settings",
        "https://code.claude.com/docs/zh-CN/memory#import-additional-files",
        "https://learn.chatgpt.com/docs/hooks",
        "https://opencode.ai/docs/skills/",
        "https://zcode.z.ai/cn/docs/skill",
    ] {
        assert!(is_docs_link(url.to_owned()), "{url}");
    }
    for url in [
        "https://code.claude.com/",
        "https://code.claude.com.example.com/docs/en/settings",
        "http://code.claude.com/docs/en/settings",
        "https://example.com/?https://code.claude.com/docs/",
        "https://opencode.ai/share/example",
        "file:///etc/hosts",
        "",
    ] {
        assert!(!is_docs_link(url.to_owned()), "{url}");
    }
}

#[test]
fn every_link_the_kind_table_gives_is_a_docs_link() {
    let mac = Mac::new();
    // Put a native file in each tool's directory so the scan produces a setup and kinds for that
    // tool.
    mac.home(".claude/CLAUDE.md", "# Me\n");
    mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    mac.home(
        ".claude/keybindings.json",
        r#"{ "bindings": [ { "context": "Chat", "bindings": { "ctrl+s": "chat:submit" } } ] }"#,
    );
    mac.home(".claude/themes/paper.json", r#"{ "name": "Paper" }"#);
    mac.home(".codex/config.toml", "model = \"x\"\n");
    let report = mac.core().scan().unwrap().report();
    let mut links = Vec::new();
    for (tool, kind) in report.tools.iter().flat_map(|t| {
        t.setups
            .iter()
            .flat_map(|s| &s.kinds)
            .map(move |kind| (t.id, kind))
    }) {
        let info = kind_info(tool, kind.id).expect("in the table");
        links.push(info.docs.clone());
        links.extend(info.facts.iter().map(|fact| fact.link.clone()));
        // Check that the documentation button in each item's detail pane can also open the
        // corresponding official page.
        for item in &kind.items {
            links.push(item_docs(tool, item.clone(), kind.id).expect("a page for every item"));
        }
    }
    for tool in ToolId::supported() {
        links.push(all_files_docs(tool).expect("a page for all files"));
        for kind in [
            KindId::CodexInstructions,
            KindId::Skills,
            KindId::Mcp,
            KindId::Settings,
        ] {
            if kind_place(tool, kind, false).is_some() {
                links.push(kind_docs(tool, kind).expect("a page for every kind"));
            }
        }
    }
    assert!(links.len() > 40);
    for link in links {
        assert!(is_docs_link(link.en.clone()), "{}", link.en);
        assert!(is_docs_link(link.zh.clone()), "{}", link.zh);
    }
}

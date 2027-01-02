//! Checks each kind's name, description, and language-specific links in the report.

use crate::fixtures::Fixture;
use layerglass_core::model::{Item, KindId, ToolId};
use layerglass_core::{
    all_files_docs, hook_events, is_registered_docs, item_docs, kind_docs, kind_info, scan,
};

#[test]
fn every_kind_a_report_shows_has_names_docs_and_sentences_with_links() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "");
    for tool in ToolId::supported() {
        f.home(&format!("{}/.keep", tool.descriptor().unwrap().root), "");
    }
    let s = scan(&f.roots);
    assert_eq!(s.report().tools.len(), 7);
    for tool in &s.report().tools {
        let page = all_files_docs(tool.id).unwrap();
        let site = page.en.split('/').take(3).collect::<Vec<_>>().join("/") + "/";
        let kinds = &tool.setups[0].kinds;
        assert!(!kinds.is_empty());
        let mut has_verify = false;
        for kind in kinds {
            let info = kind_info(tool.id, kind.id)
                .unwrap_or_else(|| panic!("{:?} {:?}", tool.id, kind.id));
            assert!(!info.name.en.is_empty() && !info.name.zh.is_empty());
            assert_eq!(kind_docs(tool.id, kind.id).as_ref(), Some(&info.docs));
            assert!(!info.facts.is_empty(), "{:?}", kind.id);
            has_verify |= info.verify.is_some();
            let facts = info.facts.iter().chain(&info.verify);
            for fact in facts.clone() {
                assert!(!fact.text.en.trim().is_empty() && !fact.text.zh.trim().is_empty());
            }
            for link in std::iter::once(&info.docs).chain(facts.map(|f| &f.link)) {
                for url in [&link.en, &link.zh] {
                    assert!(
                        url.starts_with("https://") && url.starts_with(&site),
                        "{url}"
                    );
                    assert!(!url.contains("{lang}"), "{url}");
                    assert!(is_registered_docs(url), "{url}");
                }
            }
        }
        assert!(has_verify, "{:?} has no verification instructions", tool.id);
    }
}

#[test]
fn shared_instructions_have_their_own_file_names() {
    let ag = ToolId::try_from("antigravityCli".to_owned()).unwrap();
    let name = |tool| &kind_info(tool, KindId::CodexInstructions).unwrap().name;
    assert_eq!(name(ToolId::Codex).en, "AGENTS.md");
    assert_eq!(name(ag).zh, "GEMINI.md");
    assert!(kind_info(ag, KindId::ClaudeMd).is_none());
    assert_eq!(kind_docs(ag, KindId::ClaudeMd), all_files_docs(ag));
    assert!(!is_registered_docs(
        "https://antigravity.google/docs/not-in-table/"
    ));
}

#[test]
fn claude_code_links_open_each_language_and_codex_links_open_the_english_page() {
    let claude = kind_info(ToolId::ClaudeCode, KindId::ClaudeMd).expect("CLAUDE.md");
    assert!(
        claude
            .docs
            .en
            .starts_with("https://code.claude.com/docs/en/")
    );
    assert!(
        claude
            .docs
            .zh
            .starts_with("https://code.claude.com/docs/zh-CN/")
    );
    let codex = kind_info(ToolId::Codex, KindId::CodexMcp).expect("Codex MCP");
    assert_eq!(codex.docs.en, codex.docs.zh);
    assert_eq!(
        kind_info(ToolId::ClaudeCode, KindId::Subagents)
            .expect("subagents")
            .name
            .zh,
        "子代理"
    );
}

#[test]
fn each_tool_has_a_page_for_all_its_files() {
    let claude = all_files_docs(ToolId::ClaudeCode).expect("Claude Code");
    assert!(claude.en.contains("/docs/en/") && claude.zh.contains("/docs/zh-CN/"));
    let codex = all_files_docs(ToolId::Codex).expect("Codex");
    assert!(codex.en.starts_with("https://learn.chatgpt.com/docs/"));
}

#[test]
fn documented_fields_in_named_tables_and_arrays_open_their_owning_configuration_row() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[apps.calendar.tools.create]\napprovals_reviewer = \"user\"\n\
         [model_providers.example.gateway_oauth]\ndevice_authorization_url = \"https://example.test/device\"\n\
         [features]\nmcp_lazy_stdio_startup = true\n\
         [[skills.config]]\nname = \"example\"\n\
         [[hooks.PreToolUse]]\n[[hooks.PreToolUse.hooks]]\nasync = true\n",
    );
    let s = scan(&f.roots);
    let setup = &s
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap()
        .setups[0];
    let rows = &setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .unwrap()
        .items;
    let file = s
        .report()
        .files
        .iter()
        .find(|file| file.name == "config.toml")
        .unwrap();
    let view = s.read_file(&file.id).unwrap();
    for (line, key, owner) in [
        (2, "apps.<id>.tools.<tool>.approvals_reviewer", "apps"),
        (
            4,
            "model_providers.<id>.gateway_oauth.device_authorization_url",
            "model_providers",
        ),
        (
            6,
            "features.mcp_lazy_stdio_startup",
            "features.mcp_lazy_stdio_startup",
        ),
        (8, "skills.config.<index>.name", "skills.config"),
        (11, "hooks.<Event>[].hooks[].async", "hooks"),
    ] {
        let mark = view
            .marks
            .iter()
            .find(|mark| mark.line == line && mark.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing description for {key} on line {line} of the file"));
        let row = rows
            .iter()
            .find(|row| row.name == owner && row.file == file.id)
            .unwrap();
        assert_eq!(mark.item.as_deref(), Some(row.id.as_str()));
        let sentence = layerglass_core::setting_sentence(
            ToolId::Codex,
            layerglass_core::model::ConfigDomain::Config,
            key,
        )
        .expect("documented keys should have descriptions");
        assert!(!sentence.en.is_empty() && !sentence.zh.is_empty());
        assert_ne!(sentence.en, sentence.zh);
    }
}

#[test]
fn the_docs_button_opens_a_key_s_entry_the_keybindings_page_the_themes_section_or_the_kind_s_page()
{
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "model": "opus", "notInTheDocs": 1, "permissions.allow": [] }"#,
    );
    f.home(
        ".claude/keybindings.json",
        r#"{ "bindings": [ { "context": "Chat", "bindings": { "ctrl+s": "chat:submit" } } ] }"#,
    );
    f.home(".claude/themes/paper.json", r#"{ "name": "Paper" }"#);
    f.home(
        ".claude/skills/deploy/SKILL.md",
        "---\nname: deploy\ndescription: Ship it\n---\n",
    );
    let s = scan(&f.roots);
    let setup = &s.report().tools[0].setups[0];
    // Find the item by name within the given kind and get the English page its documentation button
    // opens.
    let docs = |kind: KindId, name: &str| {
        let item: &Item = setup
            .kinds
            .iter()
            .filter(|k| k.id == kind)
            .flat_map(|k| &k.items)
            .find(|i| i.name == name)
            .unwrap_or_else(|| panic!("{name} in {kind:?}"));
        item_docs(ToolId::ClaudeCode, item, kind)
            .expect("a page")
            .en
    };
    assert_eq!(
        docs(KindId::Settings, "model"),
        "https://code.claude.com/docs/en/settings-reference#model"
    );
    // Keys missing from the official reference link to the main settings documentation page.
    assert_eq!(
        docs(KindId::Settings, "notInTheDocs"),
        kind_info(ToolId::ClaudeCode, KindId::Settings)
            .expect("settings")
            .docs
            .en
    );
    // A literal key with dots in place of a nested path should link to the main settings
    // documentation page.
    assert_eq!(
        docs(KindId::Settings, "permissions.allow"),
        kind_info(ToolId::ClaudeCode, KindId::Settings)
            .expect("settings")
            .docs
            .en
    );
    assert_eq!(
        docs(KindId::Settings, "ctrl+s"),
        "https://code.claude.com/docs/en/keybindings"
    );
    assert_eq!(
        docs(KindId::Settings, "paper"),
        "https://code.claude.com/docs/en/terminal-config#create-a-custom-theme"
    );
    assert_eq!(
        docs(KindId::Skills, "deploy"),
        kind_info(ToolId::ClaudeCode, KindId::Skills)
            .expect("skills")
            .docs
            .en
    );
}

#[test]
fn hook_events_follow_each_tool_s_docs_and_say_when_they_happen() {
    let claude = hook_events(ToolId::ClaudeCode);
    assert_eq!(claude[0].name, "SessionStart");
    assert!(claude.iter().all(|e| e.sentence.is_some()));
    let codex = hook_events(ToolId::Codex);
    let names: Vec<&str> = codex.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names[..3], ["SessionStart", "SessionEnd", "SubagentStart"]);
    assert_eq!(names.last(), Some(&"Interrupt"));
    assert_eq!(names.len(), 14);
    assert_eq!(&names[6..8], ["PreModelRequest", "PostModelRequest"]);
    assert!(codex.iter().all(|e| e.sentence.is_some()));
}

#[test]
fn codex_builtin_table_headers_have_no_line_label_and_their_children_keep_their_own() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "[model_providers.gcp]\nproject_id = 'example'\n[model_providers.amazon-bedrock]\naws.region = 'example'\n");
    f.system(
        "etc/codex/requirements.toml",
        "[permissions.filesystem]\ndeny_read = ['/example']\n",
    );
    let s = scan(&f.roots);
    for (file, line, child) in [
        ("config.toml", 1, "model_providers.gcp.project_id"),
        (
            "config.toml",
            3,
            "model_providers.amazon-bedrock.aws.region",
        ),
        ("requirements.toml", 1, "permissions.filesystem.deny_read"),
    ] {
        let file = s.report().files.iter().find(|f| f.name == file).unwrap();
        let view = s.read_file(&file.id).unwrap();
        assert!(
            !view.marks.iter().any(|m| m.line == line),
            "{child}: {:?}",
            view.marks
        );
        assert!(
            view.marks
                .iter()
                .any(|m| m.line == line + 1 && m.key.as_deref() == Some(child)),
            "{child}: {:?}",
            view.marks
        );
    }
}

#[test]
fn verification_steps_name_the_original_tools_inspection_entry() {
    for (key, kind, command) in [
        ("codex", KindId::CodexSubagents, "/subagents"),
        ("kimiCode", KindId::Subagents, "kimi --agent"),
        ("kimiCode", KindId::Hooks, "/update-config"),
        ("antigravityCli", KindId::CodexInstructions, "/context"),
        ("antigravityCli", KindId::Workflows, "/context"),
    ] {
        let id = ToolId::try_from(key.to_owned()).unwrap();
        let help = kind_info(id, kind)
            .unwrap()
            .verify
            .as_ref()
            .unwrap_or_else(|| panic!("missing verification instructions for {key} {kind:?}"));
        for text in [&help.text.zh, &help.text.en] {
            assert!(text.contains(command), "{key} {kind:?} {text}");
        }
    }
}

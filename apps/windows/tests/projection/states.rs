//! Constructs results from the core directly to check the display in both languages without relying
//! on Win32 controls.
use super::view;
use layerglass_core::model::ToolId;

#[test]
fn source_text_distinguishes_an_empty_file_from_each_unavailable_state() {
    use layerglass_core::model::{FileState::*, FileView};
    let mut file = FileView {
        id: "one".into(),
        revision: String::new(),
        state: Text,
        text: String::new(),
        marks: vec![],
        tokens: vec![],
    };
    for (state, en, zh) in [
        (Text, "", ""),
        (
            TooLarge,
            "This file is too large to display.",
            "文件过大，无法显示正文。",
        ),
        (Binary, "This is a binary file.", "这是二进制文件。"),
        (
            PrivateText,
            "Credential file. Contents hidden.",
            "按凭据文件处理，正文已隐藏。",
        ),
        (
            Sensitive,
            "Sensitive file. Contents hidden.",
            "按敏感文件处理，正文已隐藏。",
        ),
        (
            UncheckedDirectory,
            "Cannot check this directory. See Health for details.",
            "无法检查此目录。请查看健康检查。",
        ),
        (Unreadable, "Cannot read this file.", "无法读取此文件。"),
        (InvalidPlist, "Invalid property list.", "属性列表格式有误。"),
        (
            InvalidPreference,
            "Cannot decode this preference.",
            "无法解码此偏好设置。",
        ),
    ] {
        file.state = state;
        for (chinese, expected) in [(false, en), (true, zh)] {
            let shown = view::file_text(&file, chinese);
            assert_eq!(shown, expected, "{state:?} {chinese}");
            assert_eq!(shown.is_empty(), state == Text);
        }
    }
}

#[test]
fn sharing_uses_one_entry_for_the_tool_and_file_even_when_the_current_tool_is_absent() {
    use layerglass_core::model::{SharedSource, SourceEntry};
    let tools: Vec<_> = ToolId::supported().take(4).collect();
    let mut source = SharedSource {
        real: "same".into(),
        applicable: true,
        entries: tools[..3]
            .iter()
            .enumerate()
            .map(|(i, &tool)| SourceEntry {
                tool,
                file: i.to_string(),
                selected: i != 2,
                item: None,
                kind: None,
            })
            .collect(),
    };
    for (current, index) in [(tools[1], 1), (tools[2], 2), (tools[3], 0)] {
        let row = view::shared_row(&source, current, str::to_owned, true);
        assert_eq!(row.file, Some((tools[index], index.to_string())));
        let button = view::source_label(
            Some(current),
            row.file.as_ref().map(|(tool, _)| *tool),
            true,
        );
        assert_eq!(
            button.contains(layerglass_core::tool_name(tools[index])),
            current != tools[index]
        );
        assert!(row.title.contains("预计在多款工具中生效"));
        assert_eq!(row.detail.matches("预计采用").count(), 2);
        assert_eq!(row.detail.matches("未确认采用").count(), 1);
    }
    source.applicable = false;
    source.entries[1].selected = false;
    let row = view::shared_row(&source, tools[0], str::to_owned, false);
    assert!(row.title.contains("unconfirmed"));
    assert!(!row.title.contains("both"));
}

fn entry(detail: layerglass_core::model::Detail, zh: bool) -> view::Row {
    use layerglass_core::model::{Group, Item, Source};
    let item = Item {
        id: "test".into(),
        group: Group::Plain,
        source: Source::User,
        plugin: None,
        name: "sample".into(),
        file: "one".into(),
        lines: None,
        detail,
    };
    view::entry_row(&item, ToolId::ClaudeCode, "example", zh)
}

#[test]
fn settings_report_validity_scope_and_trust() {
    use layerglass_core::model::{
        Detail, LocalTrustIssue, Scope, Setting, SettingTrust::*, Shape, Value,
    };
    for (valid, only_in, trust, zh, en) in [
        (false, vec![], Satisfied, "设置有误", "Invalid setting"),
        (true, vec![Scope::Managed], Satisfied, "管理员", "managed"),
        (
            true,
            vec![],
            Required,
            "需要信任项目",
            "Project trust required",
        ),
        (
            true,
            vec![],
            Unknown {
                reason: LocalTrustIssue::SparseIndex,
            },
            "稀疏索引",
            "sparse index",
        ),
    ] {
        let setting = Detail::Setting(Setting {
            key: "sample".into(),
            topic: None,
            only_in,
            trust,
            valid,
            value: Value {
                written: None,
                shape: Shape::String,
                text: "value".into(),
                secret: None,
                count: 0,
                entries: vec![],
            },
            uses: vec![],
        });
        for (chinese, reason) in [(true, zh), (false, en)] {
            let row = entry(setting.clone(), chinese);
            assert!(row.title.contains(reason), "{}", row.title);
            assert!(row.detail.contains(reason) && row.detail.contains("value"));
        }
    }
}

#[test]
fn subagents_show_each_reason_once_and_keep_distinct_errors() {
    use layerglass_core::model::{
        AgentSkip, DefinitionDiagnostic, Detail, DiagnosticReason, Subagent,
    };
    let mut agent = Subagent {
        diagnostic: Some(DefinitionDiagnostic {
            key: "name".into(),
            reason: DiagnosticReason::AgentName,
            written: None,
            related: vec![],
            blocks_configuration: false,
        }),
        description: Some("Check examples".into()),
        scoped_name: None,
        fields: vec![],
        uses: vec![],
        skip: None,
    };
    for (zh, prefix, name, separate) in [
        (
            true,
            "sample · 个人",
            "子代理名称有误",
            "代理名称有误 · 缺少 description",
        ),
        (
            false,
            "sample · Personal",
            "Invalid subagent name",
            "Invalid agent name · Missing description",
        ),
    ] {
        for (skip, reason) in [
            (AgentSkip::BadName, name),
            (AgentSkip::NoDescription, separate),
        ] {
            agent.skip = Some(skip);
            let row = entry(Detail::Subagent(agent.clone()), zh);
            let expected = format!("{prefix} · {reason}");
            assert_eq!(row.title, expected);
            assert_eq!(row.detail.lines().next(), Some(expected.as_str()));
        }
    }
}

#[test]
fn hooks_subagents_and_source_only_kinds_explain_their_status() {
    use layerglass_core::model::{
        AgentSkip, DefinitionDiagnostic, Detail, DiagnosticReason, Hook, Keybinding, Subagent,
    };
    let diagnostic = DefinitionDiagnostic {
        key: "bad".into(),
        reason: DiagnosticReason::RequiredFields {
            fields: vec!["command".into()],
        },
        written: None,
        related: vec![],
        blocks_configuration: false,
    };
    let hook = Detail::Hook(Hook {
        group_index: 0,
        handler_index: 0,
        definition: String::new(),
        diagnostic: Some(diagnostic.clone()),
        event: "Stop".into(),
        matcher: None,
        handler: "command".into(),
        runs: String::new(),
        description: None,
        context: None,
        fields: vec![],
        uses: vec![],
        off: None,
    });
    let mut agent = Subagent {
        diagnostic: None,
        description: None,
        scoped_name: None,
        fields: vec![],
        uses: vec![],
        skip: Some(AgentSkip::NoDescription),
    };
    let skipped = Detail::Subagent(agent.clone());
    agent.diagnostic = Some(diagnostic);
    agent.skip = None;
    for (detail, zh, en) in [
        (hook, "检查字段", "Check fields"),
        (skipped, "缺少 description", "Missing description"),
        (Detail::Subagent(agent), "检查字段", "Check fields"),
        (
            Detail::Keybinding(Keybinding {
                context: "Chat".into(),
                action: None,
            }),
            "仅列出来源",
            "Source only",
        ),
    ] {
        for (chinese, reason) in [(true, zh), (false, en)] {
            let row = entry(detail.clone(), chinese);
            assert!(
                row.title.contains(reason) && row.detail.contains(reason),
                "{}",
                row.detail
            );
        }
    }
}

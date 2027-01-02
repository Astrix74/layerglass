use super::*;
use crate::catalog::fields::FieldTable;
use crate::model::Scope;
use std::collections::HashSet;

fn bilingual(text: &Bilingual) {
    assert!(!text.en.trim().is_empty() && !text.zh.trim().is_empty());
    assert_ne!(text.en, text.zh);
}

#[test]
fn all_registered_tables_have_bilingual_entries_and_unique_topics() {
    for tool in ToolId::supported() {
        let Some(texts) = tool.descriptor().unwrap().texts else {
            continue;
        };
        let mut ids = HashSet::new();
        let mut domains = Vec::new();
        for (domain, table) in texts.settings {
            assert!(!domains.contains(domain));
            domains.push(*domain);
            for topic in table.topics() {
                assert!(ids.insert(&topic.id));
                assert!(!topic.name.en.trim().is_empty() && !topic.name.zh.trim().is_empty());
            }
            assert!(table.keys().count() > 0);
            for key in table.keys() {
                assert!(
                    key.topic
                        .as_ref()
                        .is_none_or(|id| table.topics().iter().any(|t| t.id == *id))
                );
                bilingual(setting_sentence(tool, *domain, &key.written).unwrap());
            }
        }
        if let Some(fields) = texts.fields {
            assert!(!fields.rows.is_empty() || !fields.events.is_empty());
            for (owner, rows) in &fields.rows {
                assert!(!rows.is_empty());
                for row in rows {
                    bilingual(field_sentence(tool, *owner, &row.field).unwrap());
                }
            }
            for event in &fields.events {
                bilingual(event.sentence.as_ref().unwrap());
            }
        }
    }
}

#[test]
fn claude_scopes_links_and_topics_follow_the_reference() {
    let c = ToolId::ClaudeCode
        .settings_table(ConfigDomain::Config)
        .unwrap();
    assert!(c.keys().count() >= 200);
    let model = c.get("model").unwrap();
    assert_eq!(model.topic.as_deref(), Some("model-and-responses"));
    assert!(model.scope.contains(&Scope::User));
    assert_eq!(model.sentence.en, "Model a session starts with");
    assert_eq!(c.get("autoConnectIde").unwrap().scope, [Scope::Global]);
    assert!(c.has_keys_under(&["permissions"]));
    assert!(c.has_keys_under(&["sandbox", "network"]));
    assert!(!c.has_keys_under(&["env"]));
    assert!(c.find(&["permissions.allow"]).is_none());
    assert_eq!(c.topics().first().unwrap().id, "model-and-responses");
    assert_eq!(c.topics().last().unwrap().id, "global-config-settings");
    let link = c.link("model").unwrap();
    assert_eq!(
        link.en,
        "https://code.claude.com/docs/en/settings-reference#model"
    );
    assert_eq!(
        link.zh,
        "https://code.claude.com/docs/zh-CN/settings-reference#model"
    );
    assert!(c.link("notAKey").is_none());
}

#[test]
fn codex_matches_names_and_groups_by_top_level() {
    let c = ToolId::Codex.settings_table(ConfigDomain::Config).unwrap();
    assert_eq!(c.find(&["model"]).unwrap().written, "model");
    assert_eq!(
        c.find(&["mcp_servers", "docs", "command"]).unwrap().written,
        "mcp_servers.<id>.command"
    );
    assert!(c.get("mcp_servers.docs.command").is_none());
    assert!(c.has_keys_under(&["tui"]));
    assert!(c.has_keys_under(&["mcp_servers", "x"]));
    assert!(!c.has_keys_under(&["model"]));
    assert_eq!(c.topic_of("model"), Some("models"));
    assert_eq!(c.topic_of("nothing"), None);
    assert_eq!(
        setting_topics(ToolId::Codex).last().unwrap().id,
        "requirements"
    );
}

#[test]
fn fields_reject_unrecognized_lists() {
    assert!(FieldTable::read(r#"{"checked":"2026-01-01","skills":[]}"#).is_none());
}

#[test]
fn each_kind_with_a_field_table_finds_its_fields_in_both_languages() {
    for (kind, field) in [
        (FieldOwner::Skill, "disable-model-invocation"),
        (FieldOwner::Subagent, "tools"),
        (FieldOwner::OutputStyle, "keep-coding-instructions"),
        (FieldOwner::Hook, "timeout"),
        (FieldOwner::LanguageServer, "extensionToLanguage"),
        (FieldOwner::Plugin, "version"),
    ] {
        let sentence = field_sentence(ToolId::ClaudeCode, kind, field)
            .unwrap_or_else(|| panic!("{kind:?} {field} is documented"));
        assert!(
            !sentence.en.is_empty() && !sentence.zh.is_empty(),
            "{kind:?} {field}"
        );
    }
    assert!(field_sentence(ToolId::ClaudeCode, FieldOwner::Skill, "tools").is_none());
    assert!(field_sentence(ToolId::ClaudeCode, FieldOwner::Skill, "not-a-field").is_none());
}

#[test]
fn kinds_without_a_field_table_have_no_field_sentences() {
    assert!(field_sentence(ToolId::Codex, FieldOwner::Skill, "name").is_none());
    assert!(field_sentence(ToolId::ClaudeCode, FieldOwner::McpServer, "command").is_none());
}

#[test]
fn hook_events_keep_the_lifecycle_table_s_order() {
    let hooks = hook_events(ToolId::ClaudeCode);
    let events: Vec<&str> = hooks.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(events.first(), Some(&"SessionStart"));
    assert_eq!(events.last(), Some(&"SessionEnd"));
    let at = |name| events.iter().position(|e| *e == name).expect("listed");
    assert!(at("PreToolUse") < at("PostToolUse"));
}

#[test]
fn codex_builtin_sections_are_documented_by_their_children_not_the_named_entry() {
    for (domain, names) in [
        (ConfigDomain::Config, ["model_providers", "amazon-bedrock"]),
        (ConfigDomain::Config, ["model_providers", "gcp"]),
        (ConfigDomain::Requirements, ["permissions", "filesystem"]),
    ] {
        let table = ToolId::Codex.settings_table(domain).unwrap();
        assert!(table.find(&names).is_none());
        assert!(table.has_keys_under(&names));
    }
}

#[test]
fn opencode_uses_the_file_and_field_owner_to_disambiguate_names() {
    let tool = ToolId::try_from("openCode".to_owned()).unwrap();
    let server = setting_sentence(tool, ConfigDomain::Config, "plugins").unwrap();
    let terminal = setting_sentence(tool, ConfigDomain::Terminal, "plugins").unwrap();
    assert_ne!(server, terminal);
    assert!(server.zh.contains("服务器"));
    assert!(terminal.zh.contains("终端"));
    let skill = field_sentence(tool, FieldOwner::Skill, "description").unwrap();
    let command = field_sentence(tool, FieldOwner::Command, "description").unwrap();
    assert_ne!(skill, command);
    assert!(skill.zh.contains("技能"));
    assert!(command.zh.contains("命令"));
    let settings = tool.settings_table(ConfigDomain::Config).unwrap();
    assert_eq!(settings.keys().count(), 126);
    assert_eq!(
        tool.settings_table(ConfigDomain::Terminal)
            .unwrap()
            .keys()
            .count(),
        64
    );
    for name in ["timeout", "servers"] {
        assert!(settings.find(&["mcp", name]).is_none());
        assert!(settings.has_keys_under(&["mcp", name]));
    }
    for (names, key) in [
        (&["mcp", "timeout", "startup"][..], "mcp.timeout.startup"),
        (&["mcp", "servers", "docs"][..], "mcp.servers.<name>"),
        (&["mcp", "docs"][..], "mcp.<name>"),
        (&["warming"][..], "warming"),
        (&["warming", "interval"][..], "warming.interval"),
    ] {
        assert_eq!(settings.find(names).unwrap().written, key);
    }
}

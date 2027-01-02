//! Combines an item from the core and its source path into a row so the list and detail view report
//! the same outcome.
use super::{Row, diagnostic, labels};
use layerglass_core::model::{declaration::State, *};

/// The list shows the name, source, and status. The detail view adds the file path, content, and
/// references.
pub fn entry_row(item: &Item, tool: ToolId, path: &str, zh: bool) -> Row {
    let word = |en: &'static str, cn: &'static str| if zh { cn } else { en };
    let origin = match item.source {
        Source::Managed => word("Managed", "管理员"),
        Source::User => word("Personal", "个人"),
        Source::Plugin => word("Plugin", "插件"),
        Source::Synced => word("Synced", "同步"),
        Source::Project => word("Project", "项目"),
        Source::Local => word("Local", "本地"),
        Source::AutoMemory => word("Memory", "记忆"),
    };
    let invalid = word("Invalid declaration", "声明有误");
    let mut detail = String::new();
    let mut status: Option<String> = None;
    match &item.detail {
        Detail::McpServer(s) => {
            if s.diagnostic.is_some() {
                status = Some(invalid.into());
            } else if let Some(off) = &s.off {
                status = Some(labels::mcp(off, zh).into());
            }
            detail = format!(
                "{}\n{}\n{}",
                s.transport,
                s.command
                    .as_ref()
                    .or(s.url.as_ref())
                    .map(String::as_str)
                    .unwrap_or_default(),
                word("Check /mcp in a session.", "在会话中打开 /mcp 核实。")
            );
        }
        Detail::Skill(skill) => {
            if skill.diagnostic.is_some() {
                status = Some(invalid.into());
            } else if !skill.selected() {
                status = Some(word("Inactive", "未采用").into());
            }
            let description = skill.description.as_deref().unwrap_or_default();
            use layerglass_core::model::SkillAccess;
            detail = match skill.access() {
                SkillAccess::Manual | SkillAccess::Both => {
                    format!("{}\n{description}", skill.command)
                }
                SkillAccess::Automatic => {
                    format!("{}\n{description}", word("Claude only", "仅 Claude"))
                }
                SkillAccess::Unavailable | SkillAccess::Neither => description.into(),
            };
        }
        Detail::Declaration(fact) if fact.state == State::Declared => {
            let (label, reason) = labels::declared(zh);
            status = Some(label.into());
            detail = reason.into();
        }
        Detail::Declaration(fact) => {
            status = labels::outcome(fact.state, zh).map(Into::into);
        }
        Detail::Setting(value) => {
            detail = value.value.text.clone();
            status = labels::setting(value, zh);
        }
        Detail::ConfigKey(value) => {
            detail = value.value.text.clone();
            status = value
                .ignored
                .as_ref()
                .map(|ignored| labels::ignored(ignored, zh).into());
        }
        Detail::Memory(value) => {
            status = value.off.as_ref().map(|off| labels::memory(off, zh).into());
            if status.is_none() && value.on_demand {
                status = Some(word("On demand", "按需读取").into());
            }
            detail = value.paths.join("\n");
        }
        Detail::Plugin(p) => {
            detail = format!(
                "{}\n{}",
                p.marketplace,
                p.version.as_deref().unwrap_or_default()
            );
            status = Some(labels::plugin(&p.state, zh).into());
        }
        Detail::Hook(h) => {
            detail = format!(
                "{} · {}\n{}\n{}",
                h.event,
                h.matcher.as_deref().unwrap_or_default(),
                h.handler,
                h.runs
            );
            status = diagnostic::definition(
                h.diagnostic.as_ref(),
                h.off.as_ref().map(|off| labels::hook(off, zh)),
                zh,
            );
        }
        Detail::Subagent(agent) => {
            detail = agent.description.clone().unwrap_or_default();
            // An invalid name can also cause the tool to skip a subagent. If both explanations
            // describe the same issue, keep the more specific reason for skipping it.
            let issue = agent.diagnostic.as_ref().filter(|issue| {
                !matches!(
                    (&issue.reason, &agent.skip),
                    (DiagnosticReason::AgentName, Some(AgentSkip::BadName))
                )
            });
            status = diagnostic::definition(
                issue,
                agent.skip.as_ref().map(|reason| labels::agent(reason, zh)),
                zh,
            );
        }
        Detail::LanguageServer(lsp) => {
            detail = format!(
                "{}\n{}",
                lsp.languages
                    .iter()
                    .map(|v| format!("{}  {}", v.extension, v.language))
                    .collect::<Vec<_>>()
                    .join("\n"),
                lsp.command
            )
        }
        Detail::Keybinding(_)
        | Detail::Theme(_)
        | Detail::OutputStyle(_)
        | Detail::Workflow(_)
        | Detail::Memories(_)
        | Detail::CommandRules(_) => {
            status = Some(word("Source only", "仅列出来源").into());
        }
    }
    let mut title = format!("{} · {origin}", item.name);
    if let Some(status) = status {
        title.push_str(&format!(" · {status}"));
    }
    let mut detail = format!("{title}\n{}\n\n{detail}", path);
    for reference in item.uses() {
        detail.push_str(&format!("\n{}", reference.text));
    }
    Row {
        title,
        detail,
        file: Some((tool, item.file.clone())),
    }
}

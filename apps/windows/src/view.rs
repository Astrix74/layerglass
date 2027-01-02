//! Windows lists show only the current scope from the rules layer. File bodies stay out of lists,
//! filter terms, and caches shared across snapshots.
#[path = "diagnostic.rs"]
mod diagnostic;
#[path = "entry.rs"]
mod entry;
#[path = "labels.rs"]
mod labels;
pub use entry::entry_row;
pub use labels::file_text;
use layerglass_core::{kind_info, model::*, rules};
use std::collections::HashMap;

/// A row keeps only masked text suitable for display and a file ID registered in the current
/// snapshot.
pub struct Row {
    pub title: String,
    pub detail: String,
    pub file: Option<(ToolId, String)>,
}

/// The same set of items from the rules layer determines the count in the navigation list and the
/// contents of the page.
pub struct Page {
    pub title: String,
    pub rows: Vec<Row>,
}

/// All kinds for the current tool, project, and language.
pub fn pages(report: &Report, tool: ToolId, project: Option<&str>, zh: bool) -> Vec<Page> {
    let word = |en: &'static str, cn: &'static str| if zh { cn } else { en };
    let Some(t) = report.tools.iter().find(|t| t.id == tool) else {
        return vec![];
    };
    let Some(setup) = rules::shown_setup(t, &[]) else {
        return vec![];
    };
    let file_map: HashMap<_, _> = report
        .files
        .iter()
        .map(|f| (f.id.as_str(), f.path.as_str()))
        .collect();
    let path = |id: &str| file_map.get(id).copied().unwrap_or_default().to_owned();
    let scoped = project.and_then(|id| rules::project_view(report, &[], tool, id));
    if project.is_some() && scoped.is_none() {
        return vec![];
    }
    let personal;
    let global;
    let (kinds, files, issues, relations) = if let Some((config, relations)) = &scoped {
        (&config.kinds, &config.files, &config.diagnostics, relations)
    } else {
        personal = rules::setup_diagnostics(report, &[])
            .into_iter()
            .find(|d| d.tool == tool)
            .map(|d| d.diagnostics)
            .unwrap_or_default();
        global = rules::setup_relations(report, &[]);
        (&setup.kinds, &setup.files, &personal, &global)
    };
    let mut overview = Page {
        title: word("Overview", "概览").into(),
        rows: vec![Row {
            title: setup.home.clone(),
            detail: format!(
                "{}   {}\n{}\n{} · {}\n{} · {}\n\n{}",
                layerglass_core::tool_name(tool),
                t.version.as_deref().unwrap_or_default(),
                setup.home,
                word("Health", "健康检查"),
                issues.len(),
                word("Sharing", "共享关系"),
                relations.sources.len(),
                word(
                    "Local files only. Session state and registry policies are unverified.",
                    "只检查本地文件。未核实会话状态和注册表策略。"
                )
            ),
            file: None,
        }],
    };
    // The provider in local settings can't represent the effective provider after project
    // overrides.
    if project.is_none()
        && let Some(provider) = &setup.provider
    {
        let (title, detail) = match provider {
            Provider::AccountRecord { plan } => (
                word("Local account record", "本地账号记录"),
                format!(
                    "{}\n{}",
                    plan.as_deref().unwrap_or_default(),
                    word("Current subscription unverified.", "无法据此确认当前订阅。")
                ),
            ),
            Provider::Endpoint { host } => (word("Provider", "服务商"), host.clone()),
            Provider::ApiKey => (word("Authentication", "认证方式"), "API Key".into()),
            Provider::Cloud { cloud } => (
                word("Provider", "服务商"),
                match cloud {
                    Cloud::Bedrock => "Amazon Bedrock",
                    Cloud::Vertex => "Vertex AI",
                    Cloud::Foundry => "Microsoft Foundry",
                }
                .into(),
            ),
        };
        overview.rows.push(Row {
            title: title.into(),
            detail,
            file: None,
        });
    } else if project.is_none()
        && let Some(issue) = setup.provider_issue
    {
        overview.rows.push(Row {
            title: word("Provider", "服务商").into(),
            detail: match issue {
                ProviderIssue::NoRecord => word("No local account record", "未找到本地账号记录"),
                ProviderIssue::Unreadable => {
                    word("Cannot read provider information", "无法读取服务商信息")
                }
                ProviderIssue::Unknown => word("Unknown provider", "无法确定服务商"),
                ProviderIssue::NotAllowed => word(
                    "Provider not allowed by the administrator",
                    "管理员不允许当前的服务商",
                ),
            }
            .into(),
            file: None,
        });
    }
    let name = |kind| {
        kind_info(tool, kind)
            .map(|m| {
                if zh {
                    m.name.zh.clone()
                } else {
                    m.name.en.clone()
                }
            })
            .unwrap_or_else(|| word("Configuration", "配置").into())
    };
    let health = Page {
        title: word("Health", "健康检查").into(),
        rows: issues
            .iter()
            .map(|issue| {
                let state = match issue.state {
                    DiagnosticState::Problem => word("Problem", "需要检查"),
                    DiagnosticState::Unknown => word("Unknown", "尚未确认"),
                    DiagnosticState::Inactive => word("Inactive", "已停用"),
                };
                let title = format!(
                    "{} · {state} · {}",
                    name(issue.kind),
                    path(&issue.source.file)
                );
                let reason = diagnostic::reason(&issue.reason, zh);
                let mut detail = format!("{reason}\n{}", path(&issue.source.file));
                if let Some(lines) = &issue.source.lines {
                    detail.push_str(&format!(" · {}–{}", lines.from, lines.to));
                }
                if issue.blocks_configuration {
                    detail.push('\n');
                    detail.push_str(word(
                        "The whole configuration is not used until this is fixed",
                        "改正之前，整份配置都不能用",
                    ));
                }
                for related in &issue.related {
                    detail.push_str(&format!("\n{}", path(&related.file)));
                }
                Row {
                    title,
                    detail,
                    file: Some((tool, issue.source.file.clone())),
                }
            })
            .collect(),
    };
    let sharing = Page {
        title: word("Sharing", "共享关系").into(),
        rows: relations
            .sources
            .iter()
            .map(|source| shared_row(source, tool, path, zh))
            .collect(),
    };
    let mut pages = vec![overview, health, sharing];
    for kind in kinds {
        let rows = kind
            .items
            .iter()
            .map(|item| entry_row(item, tool, &path(&item.file), zh))
            .collect();
        pages.push(Page {
            title: name(kind.id),
            rows,
        });
    }
    pages.push(Page {
        title: word("Source files", "来源文件").into(),
        rows: files
            .iter()
            .map(|f| {
                let title = path(&f.file);
                Row {
                    detail: title.clone(),
                    title,
                    file: Some((tool, f.file.clone())),
                }
            })
            .collect(),
    });
    pages
}

/// Shows whether each tool is expected to use the shared source.
pub fn shared_row(
    source: &SharedSource,
    tool: ToolId,
    path: impl Fn(&str) -> String,
    zh: bool,
) -> Row {
    let word = |en: &'static str, cn: &'static str| if zh { cn } else { en };
    let title = if source.applicable {
        word(
            "Expected to apply in multiple tools",
            "预计在多款工具中生效",
        )
    } else {
        word(
            "Same file, use by individual tools unconfirmed",
            "同一文件，尚未确认各工具是否采用",
        )
    };
    let entry = source
        .entries
        .iter()
        .find(|entry| entry.tool == tool)
        .or_else(|| source.entries.first());
    let details = source
        .entries
        .iter()
        .map(|entry| {
            let state = if entry.selected {
                word("Selected", "预计采用")
            } else {
                word("Not confirmed", "未确认采用")
            };
            format!(
                "{} · {}\n{}",
                layerglass_core::tool_name(entry.tool),
                state,
                path(&entry.file)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    Row {
        title: format!(
            "{title} · {}",
            entry.map(|entry| path(&entry.file)).unwrap_or_default()
        ),
        detail: format!("{title}\n\n{details}"),
        file: entry.map(|entry| (entry.tool, entry.file.clone())),
    }
}

/// When a shared source belongs to a different tool, the button identifies the tool whose entry
/// provides access to it.
pub fn source_label(selected: Option<ToolId>, source: Option<ToolId>, zh: bool) -> String {
    let label = if zh {
        "查看已遮罩原文"
    } else {
        "View masked source"
    };
    match source {
        Some(tool) if Some(tool) != selected => {
            format!("{label} · {}", layerglass_core::tool_name(tool))
        }
        _ => label.into(),
    }
}

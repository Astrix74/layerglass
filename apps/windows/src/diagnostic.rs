//! Turns diagnostic reasons from the core and invalid values in declarations into explanations for
//! lists and detail views.
use super::labels::pick;
use layerglass_core::model::{
    DefinitionDiagnostic, DefinitionShape, DiagnosticReason, Expected, ReferenceProblem,
};

/// Describes the expected value for an invalid key. The `place` argument identifies the item's
/// position in a list. For missing fields, reports only their names.
fn refused(key: &str, place: Option<u32>, expected: &[Expected], zh: bool) -> String {
    let missing: Vec<_> = expected
        .iter()
        .filter_map(|expected| match expected {
            Expected::Field { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let or = pick(zh, (" or ", " 或 "));
    if !missing.is_empty() {
        return format!("{} {}", pick(zh, ("Missing", "缺少")), missing.join(or));
    }
    if expected.contains(&Expected::Absent) {
        return if zh {
            format!("这里不能写 {key}")
        } else {
            format!("{key} is not accepted here")
        };
    }
    if expected.is_empty() {
        return pick(zh, ("Invalid setting", "设置有误")).into();
    }
    let label = |expected: &Expected| match expected {
        Expected::Switch => ["true", "false"].join(or),
        Expected::Text => pick(zh, ("text", "文字")).into(),
        Expected::Word { text } => text.clone(),
        Expected::Shortcut => pick(zh, ("a shortcut such as ctrl-a", "快捷键，例如 ctrl-a")).into(),
        Expected::Number => pick(zh, ("a number", "数字")).into(),
        Expected::Positive => pick(zh, ("a number greater than 0", "大于 0 的数字")).into(),
        Expected::Between { least, most: None } if zh => format!("不小于 {least} 的数字"),
        Expected::Between { least, most: None } => format!("a number of at least {least}"),
        Expected::Between {
            least,
            most: Some(most),
        } if zh => format!("{least} 到 {most} 之间的数字"),
        Expected::Between {
            least,
            most: Some(most),
        } => format!("a number from {least} to {most}"),
        Expected::Whole { least, most } if least == most => least.to_string(),
        Expected::Whole {
            least: i64::MIN,
            most: i64::MAX,
        } => pick(zh, ("a whole number", "整数")).into(),
        Expected::Whole {
            least,
            most: i64::MAX,
        } if zh => format!("不小于 {least} 的整数"),
        Expected::Whole {
            least,
            most: i64::MAX,
        } => format!("a whole number of at least {least}"),
        Expected::Whole { least, most } if zh => format!("{least} 到 {most} 之间的整数"),
        Expected::Whole { least, most } => format!("a whole number from {least} to {most}"),
        Expected::List => pick(zh, ("a list", "列表")).into(),
        Expected::Table => pick(zh, ("a table", "一组键值")).into(),
        Expected::Field { name } => name.clone(),
        Expected::Absent => String::new(),
    };
    let labels = expected.iter().map(label).collect::<Vec<_>>().join(or);
    match place {
        None if zh => format!("{key} 应该写：{labels}"),
        None => format!("{key} should be {labels}"),
        Some(n) if zh => format!("{key} 的第 {n} 项应该写：{labels}"),
        Some(n) => format!("Item {n} of {key} should be {labels}"),
    }
}

/// Returns a short diagnostic for the list. Uses only allowlisted content and masked structured
/// fields.
pub(super) fn reason(issue: &DiagnosticReason, zh: bool) -> String {
    use DiagnosticReason::*;
    let labels = match issue {
        RequiredFields { fields } => {
            return format!(
                "{} · {}",
                pick(zh, ("Check fields", "检查字段")),
                fields.join(", ")
            );
        }
        LanguageConflict { extension } => {
            return format!(
                "{} · {extension}\n{}",
                pick(zh, ("Language server conflict", "语言服务器扩展名冲突")),
                pick(
                    zh,
                    (
                        "Only the first registration handles this extension. Check /plugin.",
                        "此扩展名仅由首先注册的服务器处理。请在 /plugin 中确认。"
                    )
                )
            );
        }
        TransportConflict => ("Incompatible MCP transport fields", "MCP 传输字段冲突"),
        Syntax { .. } => ("Syntax error", "语法错误"),
        Limit => ("Read limit reached", "达到读取上限"),
        HeaderTooLarge => ("Frontmatter is larger than 64 KB", "文件头超过 64 KB"),
        Unreadable => ("Cannot read this file", "无法读取此文件"),
        Reference { problem } => match problem {
            ReferenceProblem::Missing => ("Referenced file missing", "引用文件缺失"),
            ReferenceProblem::BrokenLink => ("Broken symbolic link", "软链接失效"),
            ReferenceProblem::WrongType => ("Unexpected file type", "引用类型不符"),
            ReferenceProblem::OutsideScope => (
                "The link points outside the authorized scope",
                "链接指向授权范围之外",
            ),
            ReferenceProblem::MultipleLinks => {
                ("The file has multiple hard links", "该文件有多个硬链接")
            }
            ReferenceProblem::Unavailable => ("Reference unavailable", "无法检查引用"),
            ReferenceProblem::Network => ("Remote reference not checked", "未检查远程引用"),
            ReferenceProblem::ImportLimit => ("Import limit reached", "达到导入上限"),
        },
        InvalidPlist => ("Invalid property list", "属性列表有误"),
        InvalidPreference => ("Invalid preference", "偏好设置有误"),
        Structure {
            expected: DefinitionShape::Object,
        } => ("Expected an object", "应为对象"),
        Structure {
            expected: DefinitionShape::List,
        } => ("Expected a list", "应为列表"),
        SettingLocation { .. } => ("Setting in wrong scope", "设置所在范围有误"),
        InvalidSetting => ("Invalid setting", "设置有误"),
        PreventsStartup => (
            "The whole configuration cannot load with this setting",
            "这项设置会导致整份配置无法加载",
        ),
        RefusedValue {
            key,
            place,
            expected,
        } => return refused(key, *place, expected, zh),
        UnavailableProvider => (
            "This model provider is not available",
            "这个模型服务商不可用",
        ),
        AgentName => ("Invalid agent name", "代理名称有误"),
        UnknownType => ("Unsupported type", "不支持此类型"),
        SkippedHook => ("Hook skipped", "Hook 已跳过"),
        PluginMissing => ("Plugin missing", "缺少插件"),
        PluginUnavailable => ("Plugin unavailable", "无法检查插件"),
        PluginConflict => ("Plugin conflict", "插件冲突"),
    };
    pick(zh, labels).into()
}

/// A declaration error and a reason for skipping the declaration can both apply.
pub(super) fn definition(
    issue: Option<&DefinitionDiagnostic>,
    off: Option<&str>,
    zh: bool,
) -> Option<String> {
    match (issue, off) {
        (Some(issue), Some(off)) => Some(format!("{} · {off}", reason(&issue.reason, zh))),
        (Some(issue), None) => Some(reason(&issue.reason, zh)),
        (None, reason) => reason.map(String::from),
    }
}

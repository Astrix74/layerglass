//! Windows lists and detail views share the same status text. Exhaustive matching on the core's
//! reasons keeps internal enum names and debug text out of the interface.
use layerglass_core::model::{declaration::State, *};

/// Chooses the localized text for the window's language.
pub(super) fn pick(zh: bool, labels: (&'static str, &'static str)) -> &'static str {
    if zh { labels.1 } else { labels.0 }
}

/// For items whose loading rules haven't been evaluated, gives the list a short status and explains
/// the scope of the check in the detail view.
pub(super) fn declared(zh: bool) -> (&'static str, &'static str) {
    (
        pick(zh, ("Declared", "已声明")),
        pick(
            zh,
            (
                "Declaration found. Loading has not been checked.",
                "已找到声明，尚未核对是否加载",
            ),
        ),
    )
}

/// Other outcomes for tools whose configuration comes from files. Items the tool is expected to use
/// get no status label. An unknown outcome must never count as selected.
pub(super) fn outcome(state: State, zh: bool) -> Option<&'static str> {
    let labels = match state {
        State::Selected => return None,
        State::Declared => ("Declared", "已声明"),
        State::Disabled => ("Disabled", "已禁用"),
        State::Overridden => ("Overridden", "被同名声明覆盖"),
        State::Invalid => ("Invalid declaration", "声明有误"),
        State::Unconfirmed => ("Unconfirmed", "未确认"),
    };
    Some(pick(zh, labels))
}

/// Labels the reason an MCP declaration is inactive. Approval, enablement, and overrides are
/// separate decisions.
pub(super) fn mcp(off: &McpOff, zh: bool) -> &'static str {
    use McpOff::*;
    pick(
        zh,
        match off {
            ManagedOnly => ("Managed servers only", "仅允许管理员服务器"),
            Replaced => ("Replaced by managed server", "管理员同名服务器优先"),
            Disabled => ("Disabled", "已禁用"),
            PluginDisabled => ("Disabled in plugin settings", "插件设置已禁用"),
            Requirement => ("Outside managed requirements", "不符合管理员要求"),
            UnknownRequirements => ("Requirements unreadable", "无法读取管理员要求"),
            UnknownConfig => ("Configuration unreadable", "无法读取配置"),
            Denied => ("Blocked by denylist", "被拒绝名单拦截"),
            NotAllowed => ("Not on the allowlist", "不在允许名单中"),
            PluginOnly => ("Plugin sources only", "仅允许插件来源"),
            UnknownPolicy => ("Policy match unknown", "策略匹配情况未知"),
            NeedsConfirmation => ("Confirmation unknown", "尚未核实确认状态"),
            InvalidManaged => ("Invalid managed declaration", "管理员声明有误"),
            NotApproved => ("Approval required", "需要项目批准"),
            UnknownLocalTrust => ("Local trust unknown", "本地信任状态未知"),
            DisabledHere => ("Disabled here", "在此项目中禁用"),
            Rejected => ("Rejected by project", "项目已拒绝"),
            Overridden => ("Overridden", "被同名声明覆盖"),
            UrlWithoutType => ("Missing transport type", "未指定传输类型"),
        },
    )
}

/// The project, plugins, or administrator policies can affect event handlers.
pub(super) fn hook(off: &HookOff, zh: bool) -> &'static str {
    use HookOff::*;
    pick(
        zh,
        match off {
            Disabled => ("Disabled", "已禁用"),
            PluginNameTaken => ("Another plugin has precedence", "同名插件优先"),
            UnknownPluginOrder => ("Plugin order unknown", "插件顺序未知"),
            PluginOnly => ("Plugin sources only", "仅允许插件来源"),
            InvalidType => ("Unsupported handler", "不支持此处理方式"),
            ManagedSource => ("Source restricted", "来源受限"),
            DisableAllHooks => ("All hooks disabled", "全部 Hook 已禁用"),
            AllowManagedHooksOnly | CodexManagedOnly => ("Managed hooks only", "仅允许管理员 Hook"),
            HttpUrlBlocked => ("Address blocked", "地址未获允许"),
            UnknownHttpUrl => ("Address unresolved", "地址尚未确定"),
            ComponentInactive => ("Parent component inactive", "所属组件未启用"),
            PluginAgentHooks => ("Plugin agent hooks skipped", "跳过插件子代理 Hook"),
            NeedsAgentTrust => ("Agent trust required", "需要信任子代理"),
            UnknownProjectHookTrust => ("Depends on session", "取决于会话条件"),
            UnknownConfig => ("Configuration unreadable", "无法读取配置"),
            FeatureOff => ("Hooks feature disabled", "Hook 功能已关闭"),
            UnknownRequirements => ("Requirements unreadable", "无法读取管理员要求"),
        },
    )
}

/// Even when instructions exist, the interface must explain exactly why they weren't selected.
pub(super) fn memory(off: &MemoryOff, zh: bool) -> &'static str {
    use MemoryOff::*;
    pick(
        zh,
        match off {
            Disabled => ("Disabled", "已禁用"),
            Excluded => ("Excluded", "已排除"),
            ExternalApproval => ("External import approval unconfirmed", "外部导入审批未确认"),
            ExternalApprovalFalse => (
                "External import approval recorded as false",
                "外部导入批准记录为否",
            ),
            ExternalRulePaths => (
                "External rules cannot use paths",
                "外部链接规则不能使用 paths",
            ),
            InstructionMode => ("Instruction mode", "受指令模式限制"),
            UnsupportedVersion => ("Unsupported version", "版本不支持"),
            RestrictedDirectory => ("Directory restricted", "目录受限"),
            Untrusted => ("Untrusted project", "项目未受信任"),
            ByteLimit => ("Instruction byte limit", "超出指令字节上限"),
        },
    )
}

/// The reason a Codex configuration declaration doesn't count for the current project.
pub(super) fn ignored(off: &ConfigIgnored, zh: bool) -> &'static str {
    use ConfigIgnored::*;
    pick(
        zh,
        match off {
            NotInProject => ("Not a project setting", "不适用于项目"),
            MainCheckoutHooks => ("Uses main checkout hooks", "使用主检出的 Hook"),
            Untrusted => ("Untrusted", "未受信任"),
            UnmanagedPreference => ("Unmanaged preference", "偏好未由管理员强制"),
            ManagedProviders => ("Providers set by administrator", "服务商由管理员限定"),
            OtherPermissions => ("Permissions set by another key", "权限由另一个键决定"),
        },
    )
}

/// Evidence of local plugin installation and whether the plugin is enabled.
pub(super) fn plugin(state: &PluginState, zh: bool) -> &'static str {
    use PluginState::*;
    pick(
        zh,
        match state {
            On => ("Enabled", "已启用"),
            Off => ("Disabled", "已禁用"),
            Missing => ("Installation missing", "未找到安装内容"),
            InstallationUnknown => ("Installation unknown", "安装情况未知"),
            Invalid => ("Invalid manifest", "清单有误"),
            Incompatible => ("Version mismatch", "版本不符"),
            Conflict => ("Conflicting declarations", "声明冲突"),
            NoSwitch => ("No switch found", "未发现开关"),
            Restricted => ("Restricted", "受限制"),
            Untrusted => ("Untrusted", "未受信任"),
            ContextUnknown => ("Context unknown", "上下文未知"),
            Shadowed => ("Overridden", "被同名声明覆盖"),
        },
    )
}

/// Preserves plain text as written. For other file states, explains why the body can't be
/// displayed.
pub fn file_text(file: &FileView, zh: bool) -> &str {
    use FileState::*;
    pick(
        zh,
        match file.state {
            Text => return &file.text,
            TooLarge => (
                "This file is too large to display.",
                "文件过大，无法显示正文。",
            ),
            Binary => ("This is a binary file.", "这是二进制文件。"),
            PrivateText => (
                "Credential file. Contents hidden.",
                "按凭据文件处理，正文已隐藏。",
            ),
            Sensitive => (
                "Sensitive file. Contents hidden.",
                "按敏感文件处理，正文已隐藏。",
            ),
            UncheckedDirectory => (
                "Cannot check this directory. See Health for details.",
                "无法检查此目录。请查看健康检查。",
            ),
            Unreadable => ("Cannot read this file.", "无法读取此文件。"),
            InvalidPlist => ("Invalid property list.", "属性列表格式有误。"),
            InvalidPreference => ("Cannot decode this preference.", "无法解码此偏好设置。"),
        },
    )
}

/// Lists unmet requirements for the setting's value, scope, and project trust.
pub(super) fn setting(value: &Setting, zh: bool) -> Option<String> {
    let mut reasons = vec![];
    if !value.valid {
        reasons.push(pick(zh, ("Invalid setting", "设置有误")).to_owned());
    }
    if !value.only_in.is_empty() {
        let places = value
            .only_in
            .iter()
            .map(|scope| {
                pick(
                    zh,
                    match scope {
                        Scope::User => ("personal settings", "个人设置"),
                        Scope::Project => ("project settings", "项目设置"),
                        Scope::Local => ("local settings", "本地设置"),
                        Scope::Managed => ("managed settings", "管理员设置"),
                        Scope::Global => ("global configuration", "全局配置"),
                    },
                )
            })
            .collect::<Vec<_>>()
            .join(pick(zh, (", ", "、")));
        reasons.push(if zh {
            format!("仅在{places}中生效")
        } else {
            format!("Only applies in {places}")
        });
    }
    match value.trust {
        SettingTrust::Satisfied => {}
        SettingTrust::Required => {
            reasons.push(pick(zh, ("Project trust required", "需要信任项目")).into())
        }
        SettingTrust::Unknown { reason } => {
            let why = pick(
                zh,
                match reason {
                    LocalTrustIssue::Unreadable => {
                        ("cannot read Git metadata", "无法读取 Git 元数据")
                    }
                    LocalTrustIssue::Invalid => ("invalid Git metadata", "Git 元数据有误"),
                    LocalTrustIssue::TooLarge => ("Git metadata too large", "Git 元数据过大"),
                    LocalTrustIssue::SparseIndex => {
                        ("file missing from sparse index", "Git 稀疏索引未列出此文件")
                    }
                },
            );
            reasons.push(if zh {
                format!("无法确认信任状态（{why}）")
            } else {
                format!("Trust unconfirmed ({why})")
            });
        }
    }
    (!reasons.is_empty()).then(|| reasons.join(" · "))
}

/// Explains why the tool skips a subagent or can't determine which copy to load.
pub(super) fn agent(reason: &AgentSkip, zh: bool) -> &'static str {
    use AgentSkip::*;
    pick(
        zh,
        match reason {
            PluginOnly => ("Plugin sources only", "仅允许插件来源"),
            NoName => (
                "Treated as documentation because name is missing",
                "缺少 name，按说明文档处理",
            ),
            BadName => ("Invalid subagent name", "子代理名称有误"),
            HeaderTooLarge => ("Frontmatter too large", "文件头过大"),
            NoDescription => ("Missing description", "缺少 description"),
            NoRequiredName => ("Missing name", "缺少 name"),
            NoInstructions => (
                "Missing developer_instructions",
                "缺少 developer_instructions",
            ),
            SharedName => (
                "Duplicate name, selection unknown",
                "存在同名子代理，无法确认加载哪一份",
            ),
            Overridden => ("Overridden by another subagent", "被同名子代理覆盖"),
        },
    )
}

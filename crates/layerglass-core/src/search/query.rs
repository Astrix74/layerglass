//! Parses input from the search box. Tool and kind names can narrow the search. `mcp linear` looks
//! for linear among MCP servers, and `claude mcp` limits results to Claude Code MCP servers. A
//! single term like `mcp` searches names, other fields, and file contents.
//!
//! Each tool's kind catalog supplies its official names. This module adds common search aliases.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::matching::is_space;
use super::matching::normalized;
use crate::model::{KindId, KindInfo, Query, ToolId};

/// Returns English and Chinese aliases for a kind in addition to its official name. Layerglass
/// defines these terms for search and never displays them.
fn other_words(kind: KindId) -> &'static [&'static str] {
    match kind {
        KindId::ClaudeMd => &["记忆", "memory", "指令", "规则", "rules", "自动记忆"],
        KindId::OutputStyles => &["style", "styles", "样式"],
        KindId::Skills => &["技能", "skill", "命令", "commands"],
        KindId::CodeIntelligence => &["lsp", "语言服务器"],
        KindId::Mcp => &["server", "servers"],
        KindId::Subagents => &["subagent", "agents", "agent", "代理"],
        KindId::Workflows => &["workflow", "工作流"],
        KindId::Messaging => &[
            "消息",
            "messaging",
            "跨会话",
            "crosssessioninbound",
            "sendmessage",
        ],
        KindId::Hooks => &["hook", "钩子"],
        KindId::Plugins => &["plugin", "市场", "marketplace"],
        KindId::Settings => &[
            "权限",
            "permissions",
            "env",
            "环境变量",
            "快捷键",
            "keybindings",
        ],
        KindId::CodexInstructions => &["指令", "agents.md"],
        KindId::CodexMemories => &["memories", "memory", "记忆"],
        KindId::CodexSkills => &["skills", "技能", "skill", "prompts", "自定义提示"],
        KindId::CodexMcp => &["mcp", "server", "servers", "mcp_servers"],
        KindId::CodexSubagents => &["subagents", "subagent", "agents", "agent", "代理", "子代理"],
        KindId::CodexPlugins => &["plugins", "plugin", "插件", "市场", "marketplace"],
        KindId::CodexHooks => &["hooks", "hook", "钩子"],
        KindId::CodexRules => &["rules", "rule", "规则", "命令规则"],
        KindId::CodexConfig => &[
            "config",
            "config.toml",
            "设置",
            "settings",
            "profile",
            "配置档",
        ],
    }
}

/// Returns the names used to search for a tool.
pub(super) fn tool_words(tool: ToolId) -> &'static [&'static str] {
    tool.descriptor().map_or(&[], |item| item.aliases)
}

/// Matches results using the tool's English and Chinese kind names and common aliases.
pub(super) fn kind_words(info: &KindInfo) -> impl Iterator<Item = &str> {
    [info.name.en.as_str(), info.name.zh.as_str()]
        .into_iter()
        .chain(other_words(info.kind).iter().copied())
}

/// How a term can narrow the search to one tool or several kinds with the same name. For example,
/// `mcp` matches MCP kinds across tools.
#[derive(Default)]
struct Narrowing {
    /// The tool this term names, if any.
    tool: Option<ToolId>,
    /// The kinds this term names, if any.
    kinds: Vec<KindId>,
}

/// All terms that narrow a search, indexed by their `normalized` form. If a name refers to both a
/// tool and a kind, the tool takes precedence.
static NARROWING: LazyLock<HashMap<String, Narrowing>> = LazyLock::new(|| {
    let mut words: HashMap<String, Narrowing> = HashMap::new();
    for info in ToolId::supported().flat_map(ToolId::kind_infos) {
        for word in kind_words(info) {
            let kinds = &mut words.entry(normalized(word)).or_default().kinds;
            if !kinds.contains(&info.kind) {
                kinds.push(info.kind);
            }
        }
    }
    for tool in ToolId::supported() {
        for word in tool_words(tool) {
            words.insert(
                normalized(word),
                Narrowing {
                    tool: Some(tool),
                    kinds: Vec::new(),
                },
            );
        }
    }
    words
});

/// Official kind names can span multiple words, as in Kimi Code's Agents and Subagents.
static LONGEST_NAME: LazyLock<usize> = LazyLock::new(|| {
    NARROWING
        .keys()
        .map(|name| name.split_whitespace().count())
        .max()
        .unwrap_or(1)
});

/// Tries the full name at the current position first so Agent Skills isn't parsed as separate agent
/// and skill filters.
fn matching_name(words: &[&str]) -> Option<(usize, &'static Narrowing)> {
    let limit = words.len().min(*LONGEST_NAME);
    (1..=limit).rev().find_map(|len| {
        let name = normalized(&words[..len].join(" "));
        NARROWING.get(&name).map(|narrowing| (len, narrowing))
    })
}

/// Parses `text` from the search box. Tool and kind names narrow the search only when combined with
/// other terms. A name entered alone is itself the search term.
pub fn read_query(text: &str) -> Query {
    let words: Vec<&str> = text
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    // Keep terms that don't narrow the search as typed.
    let mut written: Vec<&str> = Vec::new();
    let mut tools: Vec<ToolId> = Vec::new();
    let mut kinds: Vec<KindId> = Vec::new();
    let mut remaining = words.as_slice();
    let mut names = 0;
    while let Some((&word, rest)) = remaining.split_first() {
        let Some((len, name)) = matching_name(remaining) else {
            written.push(word);
            remaining = rest;
            continue;
        };
        names += 1;
        remaining = &remaining[len..];
        if let Some(tool) = name.tool
            && !tools.contains(&tool)
        {
            tools.push(tool);
        }
        for &kind in &name.kinds {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    let narrows = names > 1 || (names == 1 && !written.is_empty());
    let looking = if narrows { written.clone() } else { words };
    if !narrows {
        tools.clear();
        kinds.clear();
    }
    Query {
        terms: looking.iter().map(|word| normalized(word)).collect(),
        // When a kind name narrows the search, check only items and skip file contents.
        file_words: if kinds.is_empty() {
            looking.iter().map(|word| (*word).to_owned()).collect()
        } else {
            Vec::new()
        },
        listing: narrows && written.is_empty(),
        tools,
        kinds,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/search/query.rs"]
mod tests;

// The native window's scopes and kinds, shared by history, sidebar navigation, and search jumps.

/// A page in the center of the window.
enum Page: Hashable, Sendable {
    /// Overview for This Mac shows only the selected tool.
    case overview
    /// The selected tool's local configuration. Project settings may override its declarations.
    case tool(ToolId)
    /// A project page identified by the same `ProjectRow.id` the rules supply. The same folder in two tools therefore
    /// has one page.
    case project(String)
}

/// The selected tab in the current configuration workspace.
enum KindTab: Hashable, Sendable {
    /// Overview for this tool in the current scope.
    case summary
    /// Check results for the current configuration.
    case health
    /// Files shared by multiple tools in this scope.
    case shared
    /// An official kind, such as Skills.
    case kind(KindId)
    /// Every file read for this page. This entry appears last in the sidebar, separated from the official kinds because
    /// it isn't one.
    case allFiles
}

extension KindTab {
    /// Maps only kinds with the same meaning and keeps each tool's official name.
    func forTool(_ tool: ToolId) -> KindTab {
        guard case .kind(let id) = self else { return self }
        // Define kind mappings explicitly for each new tool. Fall back to Overview when there's no matching page.
        func counterpart(claude: KindId? = nil, codex: KindId? = nil) -> KindTab {
            let mapped: KindId? =
                switch tool {
                case .claudeCode: claude
                case .codex: codex
                default: codex == .codexInstructions ? .codexInstructions : claude
                }
            return mapped.map(KindTab.kind) ?? .summary
        }
        // Cover every kind. Each new kind needs an explicit mapping or a decision that only one tool offers it.
        switch id {
        case .claudeMd, .codexInstructions: return counterpart(claude: .claudeMd, codex: .codexInstructions)
        case .settings, .codexConfig: return counterpart(claude: .settings, codex: .codexConfig)
        case .skills, .codexSkills: return counterpart(claude: .skills, codex: .codexSkills)
        case .mcp, .codexMcp: return counterpart(claude: .mcp, codex: .codexMcp)
        case .hooks, .codexHooks: return counterpart(claude: .hooks, codex: .codexHooks)
        case .plugins, .codexPlugins: return counterpart(claude: .plugins, codex: .codexPlugins)
        case .subagents, .codexSubagents: return counterpart(claude: .subagents, codex: .codexSubagents)
        case .outputStyles, .codeIntelligence, .workflows, .messaging:
            return counterpart(claude: id)
        case .codexMemories, .codexRules:
            return counterpart(codex: id)
        }
    }
}

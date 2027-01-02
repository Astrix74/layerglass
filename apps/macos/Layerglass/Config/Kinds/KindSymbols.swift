// Maps configuration kinds to SF Symbols for the sidebar and kind headings. The kind determines the icon regardless of
// whether the component is enabled.

extension KindId {
    /// The SF Symbol name for this kind.
    var symbol: String {
        switch self {
        case .claudeMd, .codexInstructions: "doc.text"
        case .outputStyles: "paintbrush"
        case .skills, .codexSkills: "sparkles"
        case .codeIntelligence: "curlybraces"
        case .mcp, .codexMcp: "powerplug"
        case .subagents, .codexSubagents: "person.2"
        case .workflows: "flowchart"
        case .messaging: "bubble.left.and.bubble.right"
        case .hooks, .codexHooks: "bolt"
        case .plugins, .codexPlugins: "puzzlepiece.extension"
        case .settings, .codexConfig: "gearshape"
        case .codexMemories: "book"
        case .codexRules: "checkmark.shield"
        }
    }
}

extension KindTab {
    /// The icon for this tab in the sidebar and heading. "Source files" uses a folder.
    var symbol: String {
        switch self {
        case .kind(let id): id.symbol
        case .summary: Page.overviewSymbol
        case .health: "stethoscope"
        case .shared: "link"
        case .allFiles: "folder"
        }
    }
}

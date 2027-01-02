// Tool and project pages build kind groups here. Each kind produces rows by source, precedence or registration order.
// `KindPane` displays them and `WorkspaceScroll` handles scrolling.

import Foundation

/// Determines how to group the list for each kind and what each row shows.
enum KindSections {
    /// Builds sections for `kind` on the page for `tool`. Derives the locations beside group names from the folder of
    /// the displayed `setup`. Uses `index` to look up plugins and files. Returns an empty list when there are no items
    /// so the interface can show the hint for that kind.
    static func sections(for kind: Kind, tool: ToolId, setup: Setup, index: ReportIndex) -> [ListSection] {
        if kind.isDeclared { return declarations(kind, tool: tool, index: index) }
        // The exhaustive `switch` fails to compile when a new kind is added, so none can be overlooked.
        switch kind.id {
        case .claudeMd: return claudeMd(kind, setup: setup, index: index)
        case .codexInstructions: return personal(kind, setup: setup, row: instructionRow)
        case .codexMemories: return personal(kind, setup: setup, row: memoriesRow)
        case .skills, .codexSkills: return skills(kind, setup: setup, index: index)
        case .mcp, .codexMcp: return mcp(kind, setup: setup, index: index)
        case .subagents, .codexSubagents: return subagents(kind, setup: setup, index: index)
        case .outputStyles: return outputStyles(kind, setup: setup, index: index)
        case .workflows: return workflows(kind, setup: setup, index: index)
        case .codeIntelligence: return codeIntelligence(kind, index: index)
        case .messaging: return messaging(kind, tool: tool, index: index)
        case .hooks, .codexHooks: return hooks(kind.items, kind: kind.id, tool: tool, index: index)
        case .plugins, .codexPlugins: return plugins(kind, setup: setup)
        case .codexRules: return commandRules(kind, setup: setup, index: index)
        case .settings: return settings(kind, tool: tool, setup: setup, index: index)
        case .codexConfig: return codexConfig(kind, tool: tool, index: index)
        }
    }

    /// Explains where to put items when `kind` is empty and names the key for items declared in a configuration file.
    /// The current setup is `setup`. On project pages, `project` is the project folder. If the kind can't be configured
    /// in a project, the hint gives the personal location.
    static func empty(for kind: KindId, tool: ToolId, setup: Setup, project: String? = nil) -> EmptyHint {
        let own = project.flatMap { _ in kindPlace(tool: tool, kind: kind, inProject: true) }
        guard let place = own ?? kindPlace(tool: tool, kind: kind, inProject: false) else {
            // Kinds supplied only by plugins have no registration location.
            return .note(
                String(localized: "It comes only with plugins: turn on a plugin with a language server and it shows here"))
        }
        let folder = own == nil ? setup.home : project ?? setup.home
        let relative = place.path.replacing("<name>", with: Places.name).replacing("<global>", with: setup.global)
        let path = relative.hasPrefix("~/") || relative.hasPrefix("/") ? relative : "\(folder)/\(relative)"
        guard let key = place.key else { return .place(path) }
        return .note(String(localized: "Write it under \(key) in \(path) and it shows here"))
    }

    /// Shows the setup folder beside the group name for kinds with a single "Personal" group, such as Codex AGENTS.md
    /// and memory.
    private static func personal(_ kind: Kind, setup: Setup, row: (Item) -> ItemRow) -> [ListSection] {
        guard !kind.items.isEmpty else { return [] }
        return [
            ListSection(
                id: "\(kind.id).user", title: Source.user.label, detail: setup.home,
                rows: kind.items.map { .item(row($0)) })
        ]
    }

    /// A Codex AGENTS.md row shows the filename and the first heading in the file.
    private static func instructionRow(_ item: Item) -> ItemRow {
        guard case .memory(let memory) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        return ItemRow(id: item.id, name: item.name, hint: memory.hint ?? "", off: memory.off != nil)
    }

    /// Shows each memory directory's name and actual registered location. The file count remains unverified until the
    /// user expands the directory on demand.
    private static func memoriesRow(_ item: Item) -> ItemRow {
        guard case .memories(let memories) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        return ItemRow(id: item.id, name: item.name, hint: memories.folder.path)
    }
}

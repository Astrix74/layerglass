// The detail column creates this view from an item in the current snapshot. The Detail type determines which
// specialized view combines the source, fields, contents and conditions under which the item applies.

import SwiftUI

/// One item in the detail column.
struct ItemDetailView: View {
    /// The item ID.
    let id: String
    @Environment(ConfigurationModel.self) private var model

    /// Opens a file or memory directory by item ID and shows the item's diagnostics here.
    var body: some View {
        let placed = model.index.items[id]
        let file = placed.flatMap { model.index.files[$0.item.file] }
        if let placed, file != nil || placed.kind == .codexMemories {
            let item = placed.item
            VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                // Adding a case to `Detail` forces this exhaustive `switch` to handle it.
                switch (item.detail, file) {
                case (.declaration(let fact), let file?): DeclarationDetail(item: item, fact: fact, file: file)
                case (.memory(let memory), let file?): MemoryDetail(item: item, memory: memory, file: file)
                case (.setting(let setting), let file?): SettingDetail(item: item, setting: setting, file: file, tool: placed.tool)
                case (.keybinding(let binding), let file?): KeybindingDetail(item: item, binding: binding, file: file)
                case (.theme(let theme), let file?): ThemeDetail(item: item, theme: theme, file: file)
                case (.skill(let skill), let file?): SkillDetail(item: item, skill: skill, file: file, tool: placed.tool)
                case (.languageServer(let server), let file?):
                    LanguageServerDetail(item: item, server: server, file: file, tool: placed.tool)
                case (.plugin(let plugin), .some): PluginDetail(item: item, plugin: plugin, kind: placed.kind, tool: placed.tool)
                case (.outputStyle(let style), let file?):
                    OutputStyleDetail(item: item, style: style, file: file, tool: placed.tool)
                case (.mcpServer(let server), let file?):
                    McpServerDetail(item: item, server: server, file: file, kind: placed.kind, tool: placed.tool)
                case (.subagent(let agent), let file?): SubagentDetail(item: item, agent: agent, file: file, tool: placed.tool)
                case (.workflow(let workflow), let file?): WorkflowDetail(item: item, workflow: workflow, file: file)
                case (.hook(let hook), let file?): HookDetail(item: item, hook: hook, file: file, tool: placed.tool)
                case (.configKey(let key), let file?): ConfigKeyDetail(item: item, key: key, file: file, tool: placed.tool)
                case (.memories(let memories), _): MemoriesDetail(item: item, memories: memories)
                case (.commandRules(let rules), let file?): CommandRulesDetail(item: item, rules: rules, file: file)
                case (_, nil): EmptyView()
                }
                let diagnostics = model.currentDiagnostics.items[item.id, default: []]
                if !diagnostics.isEmpty {
                    Card {
                        CardRow {
                            DiagnosticNotes(diagnostics: diagnostics, detailed: true)
                        }
                    }
                }
            }
        } else {
            absence
        }
    }

    /// What to show when the item can't be found. Missing or unavailable project data doesn't prove the item was
    /// removed from the file. The data may still be loading, the calculation may have failed or the project itself may
    /// be gone.
    @ViewBuilder private var absence: some View {
        switch model.projectID.map(model.projectState) {
        case .loading:
            LoadingView()
                .frame(maxWidth: .infinity)
        case .failed(let reason):
            Text(verbatim: reason)
                .foregroundStyle(.supportingText)
        case .absent:
            Text("This project isn't in the setups on screen")
                .foregroundStyle(.supportingText)
        case .ready, nil:
            Text("This item is no longer in the file")
                .foregroundStyle(.supportingText)
        }
    }
}

/// A row of tags, such as a rule's `paths` or the colors a theme changes.
struct TagRow: View {
    /// The tags to display.
    let tags: [RowTag]

    var body: some View {
        HStack(spacing: Layout.tightSpacing) {
            ForEach(tags, id: \.self) { tag in
                TagView(tag: tag)
            }
        }
    }
}

// Sharing shows one card per file on disk. Each card lists which tools read the file and from where. Clicking a row
// opens that location in the corresponding tool's view.
import SwiftUI

/// Files that multiple tools can read in the current scope.
struct SharedPage: View {
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        let sources = model.visibleSources
        PageHeading(title: String(localized: "Sharing"), symbol: KindTab.shared.symbol) { EmptyView() }
        if sources.isEmpty {
            Card {
                CardRow { Text("No file here is shared by several tools").foregroundStyle(.supportingText) }
            }
        }
        LazyVStack(spacing: Layout.sectionSpacing) {
            ForEach(sources, id: \.real) { source in
                Card {
                    HStack(alignment: .firstTextBaseline) {
                        Text(verbatim: model.name(of: source)).font(.headline).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: Layout.rowSpacing)
                        Text(source.applicable ? "Expected to apply in multiple tools" : "Same file · not confirmed that each tool uses it")
                            .font(.subheadline).foregroundStyle(.supportingText)
                    }
                } content: {
                    // When no tool has evidence of using the file, the card already says so at the top. Don't repeat
                    // that on each row.
                    let mixed = source.entries.contains(where: \.selected)
                    ForEach(source.entries, id: \.self) { row($0, marked: mixed && !$0.selected) }
                }
            }
        }
    }

    /// Shows where a tool reads the file. If any entry is selected, `marked` adds an "Unconfirmed" tag to each
    /// unselected entry.
    @ViewBuilder private func row(_ entry: SourceEntry, marked: Bool) -> some View {
        if let file = model.index.files[entry.file] {
            Button {
                model.openShared(entry)
            } label: {
                CardRow {
                    HStack(spacing: Layout.rowSpacing) {
                        ToolBadge(tool: entry.tool, size: Layout.sidebarBadgeSize, label: entry.tool.name).accessibilityHidden(true)
                        Text(verbatim: entry.tool.name)
                        Text(verbatim: file.path).lineLimit(1).truncationMode(.middle).foregroundStyle(.supportingText)
                        Spacer(minLength: Layout.rowSpacing)
                        if marked {
                            TagView(tag: RowTag(text: String(localized: "Unconfirmed")))
                        }
                        ForwardArrow()
                    }
                }.contentShape(Rectangle())
            }
            .buttonStyle(.plain).clickableRow().help(file.path)
            .accessibilityIdentifier("sharing:\(entry.tool):\(file.id)")
        }
    }
}

extension ConfigurationModel {
    /// The shared file's name. Skill files are all named `SKILL.md`, so the containing folder supplies the name.
    func name(of source: SharedSource) -> String {
        let path = source.entries.first.flatMap { index.files[$0.file]?.path } ?? ""
        let parts = path.split(separator: "/").map(String.init)
        guard let last = parts.last else { return path }
        return last == "SKILL.md" && parts.count > 1 ? parts[parts.count - 2] : last
    }
}

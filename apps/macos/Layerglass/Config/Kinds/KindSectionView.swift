// Each list group appears as a card with rows inside. Above it are the group name, gray supporting text and a count on
// the right. Settings and configuration file cards show the file path and type of settings above them. On a format
// error, the card shows only the affected line and the reason. `KindSections` prepares the groups and rows. This view
// only draws them.

import SwiftUI

/// Places headings, diagnostics and individual items for one kind directly in the lazy list as rows. Search can find
/// rows by ID before they're drawn.
struct KindSectionList: View {
    /// Cards already grouped for the current tool or project.
    let sections: [ListSection]
    @Environment(ConfigurationModel.self) private var model

    /// Splits a card into independent rows while preserving each group's rounded ends, separators and original heading.
    private struct Line: Identifiable {
        /// Group headings, diagnostics and items use stable row IDs for layout and positioning in the same lazy list.
        enum Content {
            case header(ListSection)
            case issues([ConfigurationDiagnostic])
            case row(ListRow)
        }
        /// The stable ID used to scroll to search results and update the list.
        let id: String
        /// Selects the heading, diagnostic or item to render.
        let content: Content
        /// Tells a heading whether its group comes first on the page. Tells a content row whether it's first in its
        /// group so it can set the top padding and rounded corners.
        let first: Bool
        /// Determines bottom padding and rounded corners for card content rows. Always false for group headings.
        let last: Bool
    }

    /// Organizes only IDs and groups without creating row views or measuring text.
    private var lines: [Line] {
        var lines: [Line] = []
        let diagnostics = model.currentDiagnostics
        for (index, section) in sections.enumerated() {
            let issues =
                section.card.map { card in
                    diagnostics.files[card.file, default: []].filter { $0.source.item == nil && $0.source.file == card.file }
                } ?? []
            lines.append(Line(id: "header/" + section.id, content: .header(section), first: index == 0, last: false))
            if !issues.isEmpty {
                lines.append(Line(id: "issues/" + section.id, content: .issues(issues), first: true, last: section.rows.isEmpty))
            }
            for (position, row) in section.rows.enumerated() {
                lines.append(
                    Line(id: row.id, content: .row(row), first: position == 0 && issues.isEmpty, last: position + 1 == section.rows.count))
            }
        }
        return lines
    }

    /// Passes group headings, diagnostics and items to the lazy list in their original order and restores the current
    /// selection indicator.
    var body: some View {
        let open: String? = if case .item(let id) = model.panel.current { model.mergedRow(of: id) } else { nil }
        let flashed = model.changes.flashed
        let reveal = model.reveal.map(model.mergedRow(of:))
        let diagnostics = model.currentDiagnostics
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(lines) { line in
                Group {
                    switch line.content {
                    case .header(let section):
                        SectionHeaderView(section: section)
                            .padding(.horizontal, Layout.cardPadding)
                            .padding(.top, line.first ? 0 : Layout.sectionSpacing)
                            .padding(.bottom, Layout.cardTitleGap)
                    case .issues(let issues):
                        CardRow { DiagnosticNotes(diagnostics: issues, category: issues.first?.kind) }
                            .modifier(CardLine(first: line.first, last: line.last))
                    case .row(let row):
                        VStack(alignment: .leading, spacing: 0) {
                            switch row {
                            case .item(let item):
                                SelectableRow(
                                    row: item, selected: open == item.id, flashing: flashed.contains(item.id),
                                    sharedBy: sharedTools(item.id), diagnostic: diagnostics.first(diagnostics.items[item.id])
                                )
                                .equatable()
                                if item.hook != nil, !line.last {
                                    Divider().padding(.horizontal, Layout.cardPadding).accessibilityHidden(true)
                                }
                            case .heading(let heading):
                                CardRow { HeadingRowView(heading: heading) }
                            }
                        }.modifier(CardLine(first: line.first, last: line.last))
                    }
                }
                .revealedBySearch(id: line.id, wanted: reveal == line.id)
            }
        }.scrollTargetLayout()
    }

    /// Finds other tools where the item in this row is available. Runs only for visible rows.
    private func sharedTools(_ id: String) -> [ToolId] {
        var tools: [ToolId] = []
        for shared in model.sharedWith(id) where !tools.contains(shared.by) { tools.append(shared.by) }
        return tools
    }
}

/// Adjacent rows in a card share a background. Only the outer edges of the first and last rows get the original padding
/// and rounded corners.
private struct CardLine: ViewModifier {
    /// Rounds the top corners at the start of a group.
    let first: Bool
    /// Rounds the bottom corners at the end of a group.
    let last: Bool
    /// Sets padding and rounded background corners according to the row's position at either end. Adjacent rows share a
    /// continuous card background.
    func body(content: Content) -> some View {
        let top = first ? Layout.cardCornerRadius : 0
        let bottom = last ? Layout.cardCornerRadius : 0
        content.padding(.top, first ? Layout.cardInset : 0)
            .padding(.bottom, last ? Layout.cardInset : 0)
            .background(
                Color.card,
                in: UnevenRoundedRectangle(
                    topLeadingRadius: top, bottomLeadingRadius: bottom,
                    bottomTrailingRadius: bottom, topTrailingRadius: top))
    }
}

/// A clickable row that opens the item in the detail column. It has a background while open and flashes briefly after a
/// change. Compares only what the row shows, whether it's open and whether it's flashing. Skips redrawing when all
/// three are unchanged.
private struct SelectableRow: View, Equatable {
    /// What the row displays.
    let row: ItemRow
    /// Whether the item is open in the detail column.
    let selected: Bool
    /// Whether the item is flashing after a recent change.
    let flashing: Bool
    /// Other tools that also read this item, shown at the far right of the row.
    let sharedBy: [ToolId]
    /// The diagnostic to explain first for this row in the current scope.
    let diagnostic: ConfigurationDiagnostic?
    @Environment(ConfigurationModel.self) private var model

    /// Opens details by ID on click. The row background reflects selection, hover and recent changes. The row also
    /// shows sharing and diagnostics.
    var body: some View {
        Button {
            model.openItem(row.id)
        } label: {
            CardRow {
                ItemRowView(row: row, sharedBy: sharedBy, diagnostic: diagnostic)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .clickableRow(selected: selected)
        .flashing(flashing)
    }

    /// Two rows are equal when their displayed content, open state and flash state match.
    nonisolated static func == (left: Self, right: Self) -> Bool {
        left.row == right.row && left.selected == right.selected && left.flashing == right.flashing
            && left.sharedBy == right.sharedBy && left.diagnostic == right.diagnostic
    }
}

/// A group heading shows the group name, gray supporting text and a count on the right. A file card uses the file path
/// as its group name, with a file icon before it and a "Whole file" button on the right.
private struct SectionHeaderView: View {
    /// The group this heading describes.
    let section: ListSection
    @Environment(ConfigurationModel.self) private var model
    /// When details are open, shows only the button icon to leave room for the file path.
    @Environment(\.isNarrowPage) private var narrow

    /// Shows the heading, count and source actions appropriate to a regular group or source file card.
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            if section.card != nil {
                Image(systemName: "doc")
                    .foregroundStyle(.supportingText)
                    .accessibilityHidden(true)
            }
            if let event = section.hookEvent {
                HookSectionTitle(timing: section.title, event: event)
            } else {
                Text(verbatim: section.title)
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            if let detail = section.detail {
                Text(verbatim: detail)
                    .font(.subheadline)
                    .foregroundStyle(.supportingText)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            if let card = section.card {
                if let count = card.count {
                    Text(verbatim: count)
                        .font(.subheadline)
                        .foregroundStyle(.supportingText)
                }
                Button {
                    model.openFile(card.file)
                } label: {
                    if narrow {
                        Label("Whole file", systemImage: "arrow.up.left.and.arrow.down.right").labelStyle(.iconOnly)
                    } else {
                        Label("Whole file", systemImage: "arrow.up.left.and.arrow.down.right")
                    }
                }
                .buttonStyle(.bordered)
                .help("Whole file")
                .revealedByFocus()
            } else {
                Text(section.count, format: .number)
                    .font(.subheadline.monospacedDigit())
                    .foregroundStyle(.supportingText)
            }
        }
    }
}

/// Starts with a description of when the event occurs, then shows its configured name for comparison. Stacks them
/// vertically when space is tight to keep the full description visible.
private struct HookSectionTitle: View {
    /// When the event occurs, in the current language.
    let timing: String
    /// The event name used in the configuration file.
    let event: String

    /// Fits the trigger event and its description into the available width, using an alternate layout in narrow
    /// windows.
    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                description
                name
            }
            .fixedSize(horizontal: true, vertical: false)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                description
                name
            }
        }
    }

    /// Uses the event description as the group heading and allows it to wrap in narrow spaces.
    private var description: some View {
        Text(verbatim: timing)
            .font(.headline)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
    }

    /// The original event name spelled exactly as in the configuration file.
    private var name: some View {
        Text(verbatim: event)
            .font(.footnote.monospaced())
            .foregroundStyle(.supportingText)
            .lineLimit(1)
            .truncationMode(.middle)
    }
}

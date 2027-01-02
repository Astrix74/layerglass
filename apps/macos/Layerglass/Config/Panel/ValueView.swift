// Shows the complete value in the detail view. Scalars appear verbatim. Lists and objects expand one level at a time
// from the core's preorder tree, with each name above its value. Each node uses its own `Written` to locate its source
// and reveal secrets. A merged container may have no single source. The current detail entry stores expansion state by
// the stable `Entry.id` so it survives refreshes and back navigation.

import SwiftUI

/// Displays a complete value for settings keys, MCP environment variables, and front matter fields.
struct ValueView: View {
    /// The value and all its descendants from the core, with secrets already masked.
    let value: Value
    /// Quotes JSON strings to distinguish them from identically spelled booleans when comparing the original and
    /// effective values.
    var quoteString = false
    @Environment(ConfigurationModel.self) private var model

    /// Displays simple values as text that can be masked and nested data as a tree.
    var body: some View {
        if !value.shape.isNested {
            SecretText(
                text: quoteString && value.shape == .string && value.secret == nil ? value.text.debugDescription : value.summary,
                secret: value.secret,
                file: value.written.flatMap { model.index.files[$0.file] })
        } else if value.entries.isEmpty {
            Text("empty")
                .foregroundStyle(.supportingText)
        } else {
            let owner = model.panel.current
            ValueTree(
                entries: value.entries, owner: owner,
                kept: owner.flatMap { model.panelMemory.expandedValues[$0] } ?? [])
        }
    }
}

/// A container's tree in preorder. The root's immediate children are always visible. Users expand nested containers.
private struct ValueTree: View {
    /// All descendants, with the root's immediate children at depth 0.
    let entries: [Entry]
    /// The detail entry that owned the tree when it first appeared. Keeps that owner as old content fades out so
    /// expansion state can't leak into a newly opened file.
    @State private var owner: PanelEntry?
    @State private var expanded: Set<String>
    /// The width of the value column. Deeply nested children retain a minimum readable width, and the system scrolls
    /// horizontally to show any overflow.
    @State private var width = Layout.valueMinWidth
    @Environment(ConfigurationModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// `kept` contains the expanded nodes saved for this detail entry. Their IDs are independent of file line numbers.
    init(entries: [Entry], owner: PanelEntry?, kept: Set<String>) {
        self.entries = entries
        _owner = State(initialValue: owner)
        _expanded = State(initialValue: kept)
    }

    /// Arranges list or dictionary members by depth and allows horizontal scrolling for long content.
    var body: some View {
        let rows = ValueRows.visible(entries, expanded: expanded)
        let needsScroll = rows.contains {
            CGFloat($0.entry.depth) * Layout.valueIndent + Layout.valueMinWidth > width
        }
        let content = VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            ForEach(rows) { row in
                let indent = CGFloat(row.entry.depth) * Layout.valueIndent
                entryRow(row)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("value-entry:\(row.entry.id)")
                    // Fit the ordinary grid to the current column width. The previous frame's width mustn't hold the
                    // detail column open as it shrinks.
                    .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
                    .frame(width: needsScroll ? max(width - indent, Layout.valueMinWidth) : nil, alignment: .leading)
                    .padding(.leading, indent)
                    .transition(Motion.rowInOut)
            }
        }
        // Scroll horizontally only when indentation cuts into the minimum readable width. Common request headers and
        // environment variables share the detail view's vertical viewport.
        Group {
            if needsScroll {
                ScrollView(.horizontal) { content }
            } else {
                content.frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            }
        }
        // Fit the horizontal scroll area to the content height so the enclosing detail view still handles all vertical
        // scrolling.
        .fixedSize(horizontal: false, vertical: true)
        .onGeometryChange(for: CGFloat.self) {
            $0.size.width
        } action: {
            width = $0
        }
        // SwiftUI may reuse positions when fields are added or moved. Restore expansion state using stable IDs for the
        // current detail entry.
        .onChange(of: entries.map(\.id)) {
            expanded = owner.flatMap { model.panelMemory.expandedValues[$0] } ?? []
        }
    }

    /// An entry's name, value, and actual source. The container button controls expansion and the source link opens the
    /// corresponding lines in the file.
    @ViewBuilder private func entryRow(_ row: ValueRow) -> some View {
        let entry = row.entry
        VStack(alignment: .leading, spacing: Layout.titleGap) {
            if entry.shape.isNested, entry.count > 0 {
                let open = expanded.contains(entry.id)
                Button {
                    Motion.moving(reduce: reduceMotion) { toggle(entry.id) }
                } label: {
                    HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                        Image(systemName: open ? "chevron.down" : "chevron.right")
                            .font(.caption)
                            .frame(width: Layout.disclosureWidth)
                        Text(verbatim: row.name)
                            .font(.callout.monospaced())
                        Text(verbatim: entry.summary)
                            .font(.caption)
                            .foregroundStyle(.supportingText)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .revealedByFocus()
                .accessibilityValue(open ? Text("Expanded") : Text("Collapsed"))
                .accessibilityIdentifier("value:\(entry.id)")
            } else {
                Text(verbatim: row.name)
                    .font(.callout.monospaced())
                    .foregroundStyle(.supportingText)
                    .textSelection(.enabled)
                if entry.shape.isNested {
                    Text("empty")
                        .foregroundStyle(.supportingText)
                } else {
                    SecretText(
                        text: entry.summary, secret: entry.secret,
                        file: entry.written.flatMap { model.index.files[$0.file] })
                }
            }
            ValueSource(written: entry.written)
        }
    }

    /// Toggles one node's expansion state and updates only its record in the owning detail entry.
    private func toggle(_ id: String) {
        let opening = !expanded.contains(id)
        if opening { expanded.insert(id) } else { expanded.remove(id) }
        guard let owner, model.panel.current == owner else { return }
        if opening {
            model.panelMemory.expandedValues[owner, default: []].insert(id)
        } else {
            model.panelMemory.expandedValues[owner, default: []].remove(id)
        }
    }
}

/// The value's actual source. A merged container has no single location, so each child shows its own source below.
struct ValueSource: View {
    /// The file ID and line numbers recorded by the core.
    let written: Written?
    /// Uses this report's file metadata to display the location and verify the revision.
    @Environment(ConfigurationModel.self) private var model

    /// Links back to the original text at the value's declaration.
    var body: some View {
        if let written, let file = model.index.files[written.file] {
            WrittenLink(file: file, lines: written.lines)
                .font(.caption)
        }
    }
}

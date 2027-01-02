// An item row shows the name on the left, a short description in the middle and tags and values on the right. If
// another tool reads the item too, its small logo appears at the far right. Rows, card subheadings and small tags all
// use system fonts and colors. Only text copied directly from a file uses a monospaced font, including key names,
// commands, values and path rules. See "Interface appearance" in docs/code-style.md.

import SwiftUI

/// One item row.
struct ItemRowView: View {
    /// What the row displays.
    let row: ItemRow
    /// Other tools that read this item from the same file on disk.
    var sharedBy: [ToolId] = []
    /// Shows only the first specific diagnostic reason in a row.
    var diagnostic: ConfigurationDiagnostic? = nil
    /// The name column narrows with the page when details are open.
    @Environment(\.isNarrowPage) private var narrow

    /// Chooses the row layout for a regular item or hook and adds sharing indicators and diagnostics.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            if let hook = row.hook {
                HStack(spacing: Layout.rowSpacing) {
                    HookRowView(row: row, facts: hook)
                    sharedBadges
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
            } else {
                standardRow
            }
            if let diagnostic {
                DiagnosticCaption(diagnostic: diagnostic)
            }
        }
        .padding(.leading, indent)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("row:\(row.name)")
    }

    /// Indents an imported file relative to the name in the importing row, including the width of the sequence number.
    private var indent: CGFloat {
        row.depth == 0 ? 0 : Self.orderWidth + CGFloat(row.depth) * Layout.importIndent
    }

    /// The combined width of the sequence number and the gap after it.
    private static let orderWidth = Layout.orderColumnWidth + Layout.rowSpacing

    /// Dims the name and value of an item that has no effect. Leaves the reason and tags at full strength because
    /// they're especially important to read then.
    private var strength: Double { row.off ? Layout.offOpacity : 1 }

    /// For settings with a value, a narrow layout has room for only the key and value. The description remains
    /// available in details.
    private var shownHint: String? { narrow && row.wide && row.value != nil ? nil : row.hint }

    /// Keeps the name, description and tags in a horizontal row for other configuration items.
    private var standardRow: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            if let number = row.number {
                Text(number, format: .number)
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.supportingText)
                    .frame(minWidth: Layout.orderColumnWidth, alignment: .leading)
            }
            name.opacity(strength)
            if let hint = shownHint {
                Text(verbatim: hint)
                    .font(row.hintMono ? .body.monospaced() : .body)
                    .foregroundStyle(.supportingText)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            Spacer(minLength: Layout.rowSpacing)
            ForEach(row.tags, id: \.self) { tag in
                // Short source and status labels become unrecognizable when clipped, so truncate them last in narrow
                // layouts. Truncate potentially long monospaced tags such as paths first.
                TagView(tag: tag).layoutPriority(tag.style == .mono ? 0 : 2)
            }
            ForEach(Array(row.lost.enumerated()), id: \.offset) { _, lost in
                Text(verbatim: lost)
                    .font(row.valueMono ? .body.monospaced() : .body)
                    .strikethrough()
                    .foregroundStyle(.supportingText)
                    .lineLimit(1)
                    .layoutPriority(1)
                    // VoiceOver can't convey the strikethrough, so say that the value is overridden.
                    .accessibilityLabel(Text("Overridden: \(lost)"))
            }
            if let value = row.value {
                // In narrow layouts, truncate the middle column's description first to keep as much of the value as
                // possible.
                Text(verbatim: value)
                    .font(row.valueMono ? .body.monospaced() : .body)
                    .foregroundStyle(.supportingText)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .layoutPriority(1)
                    .opacity(strength)
            }
            sharedBadges
        }
    }

    /// Shared items and hooks use the same tool logos aligned to the row's text baseline.
    private var sharedBadges: some View {
        ForEach(sharedBy, id: \.self) { tool in
            ToolBadge(
                tool: tool, size: Layout.miniBadgeSize, label: String(localized: "Also configured for \(tool.name)")
            )
            .help(Text("Also configured for \(tool.name)"))
            .alignmentGuide(.firstTextBaseline) { size in size[VerticalAlignment.center] + Layout.badgeBaseline }
        }
    }

    /// Gives the name a fixed-width column when there's a description so descriptions line up. Otherwise, the name
    /// takes the full width.
    @ViewBuilder private var name: some View {
        let text = Text(verbatim: row.name)
            .font(row.mono ? .body.monospaced() : .body)
            .lineLimit(1)
            .truncationMode(.middle)
        if shownHint != nil {
            let full = row.wide ? Layout.keyColumnWidth : Layout.nameColumnWidth
            let column = narrow ? full * Layout.narrowColumnRatio : full
            // Narrow the name column for indented and numbered rows so descriptions still line up.
            let taken = row.number == nil ? indent : Self.orderWidth
            text.frame(width: max(column - taken, 0), alignment: .leading)
        } else {
            text
        }
    }
}

/// A card subheading, such as a group in the settings reference or a keyboard shortcut context.
struct HeadingRowView: View {
    /// The subheading to display.
    let heading: Heading

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Text(verbatim: heading.title)
                .font(.caption.weight(.semibold))
            if let note = heading.note {
                Text(verbatim: note)
                    .font(.caption)
                    .lineLimit(1)
            }
            Spacer()
            Text(heading.count, format: .number)
                .font(.caption.monospacedDigit())
        }
        .foregroundStyle(.supportingText)
    }
}

/// A small tag on the right of a row.
struct TagView: View {
    /// The tag to display.
    let tag: RowTag

    var body: some View {
        Text(verbatim: tag.text)
            .font(tag.style == .mono ? .caption.monospaced() : .caption)
            .foregroundStyle(foreground)
            .lineLimit(1)
            .padding(.horizontal, Layout.tagPadding)
            .background(background, in: Capsule())
    }

    /// Uses orange text for items needing attention, green for enabled items and a distinct color for each source.
    /// Other tags use the description text color.
    private var foreground: AnyShapeStyle {
        switch tag.style {
        case .warn: AnyShapeStyle(.orange)
        case .on: AnyShapeStyle(.green)
        case .source(let source): source.tint.map { AnyShapeStyle($0) } ?? AnyShapeStyle(.supportingText)
        case .plain, .mono: AnyShapeStyle(.supportingText)
        }
    }

    /// Uses a faint tint of the text color for the background and the system's light gray for tags without a color.
    private var background: AnyShapeStyle {
        switch tag.style {
        case .warn: AnyShapeStyle(Color.orange.opacity(Layout.tagTint))
        case .on: AnyShapeStyle(Color.green.opacity(Layout.tagTint))
        case .source(let source):
            source.tint.map { AnyShapeStyle($0.opacity(Layout.tagTint)) } ?? AnyShapeStyle(.quaternary)
        case .plain, .mono: AnyShapeStyle(.quaternary)
        }
    }
}

extension Source {
    /// On project pages, source tags use purple for project sources, orange for local ones, green for auto memory, red
    /// for administrator settings and blue for plugins. Personal sources and those synced from claude.ai have no tint
    /// and use `supportingText`.
    var tint: Color? {
        switch self {
        case .project: .purple
        case .local: .orange
        case .autoMemory: .green
        case .managed: .red
        case .plugin: .blue
        case .user, .synced: nil
        }
    }
}

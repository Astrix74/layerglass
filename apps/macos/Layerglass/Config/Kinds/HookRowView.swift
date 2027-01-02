// Each hook row shows the target above its metadata, which can wrap when the detail column opens. A description
// and activation conditions can add more lines. In both light and dark appearances, separate status labels help
// users spot actions that won't run.

import SwiftUI

/// The list content for one hook. `KindSectionList` and its selectable rows handle clicks and selection and report
/// search targets to `WorkspaceScroll`.
struct HookRowView: View {
    /// The item's target name and any confirmed problems.
    let row: ItemRow
    /// The match, handler type and source for this item.
    let facts: HookRowFacts

    /// Combines the trigger conditions, handler type and target into one selectable hook.
    var body: some View {
        HStack(alignment: .top, spacing: Layout.rowSpacing) {
            Image(systemName: facts.symbol)
                .font(.body)
                .foregroundStyle(.secondary)
                .frame(width: Layout.sidebarBadgeSize)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(verbatim: row.name)
                    .font((row.mono ? Font.body.monospaced() : .body).weight(.medium))
                    .foregroundStyle(row.off ? AnyShapeStyle(.supportingText) : AnyShapeStyle(.primary))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(Text(verbatim: row.name))
                if let hint = row.hint {
                    Text(verbatim: hint).font(.callout).foregroundStyle(.supportingText).lineLimit(2)
                }
                metadata
                if let activation = facts.activation {
                    Text(verbatim: activation)
                        .font(.footnote)
                        .foregroundStyle(.supportingText)
                        .fixedSize(horizontal: false, vertical: true)
                }
                ForEach(row.tags, id: \.self) { tag in
                    Label {
                        Text(verbatim: tag.text)
                            .fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image(systemName: tag.style == .warn ? "exclamationmark.triangle" : "info.circle")
                            .foregroundStyle(tag.style == .warn ? AnyShapeStyle(.orange) : AnyShapeStyle(.supportingText))
                            .accessibilityHidden(true)
                    }
                    .font(.footnote)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// Places the match, type and source together when space allows. Moves a long match to its own line to leave room
    /// for the source.
    private var metadata: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Layout.tightSpacing) {
                if facts.match != nil {
                    match
                    separator
                }
                actionAndSource
            }
            .fixedSize(horizontal: true, vertical: false)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                match
                actionAndSource
            }
        }
        .font(.footnote)
        .foregroundStyle(.supportingText)
    }

    /// Shows the match first. Users can read long rules in full on hover or in the detail view.
    @ViewBuilder private var match: some View {
        if let match = facts.match {
            Text(verbatim: match)
                .fontWeight(.medium)
                .lineLimit(1)
                .truncationMode(.middle)
                .help(Text(verbatim: match))
        }
    }

    /// Places the type and source side by side. Shows only the source if the target already names the type.
    private var actionAndSource: some View {
        HStack(spacing: Layout.tightSpacing) {
            if row.name != facts.action, !facts.action.isEmpty {
                Text(verbatim: facts.action)
                separator
            }
            Text(verbatim: facts.source)
                .help(Text(verbatim: facts.source))
        }
        .lineLimit(1)
        .truncationMode(.middle)
    }

    /// A separator dot within the row. VoiceOver only needs to read the text on either side in order.
    private var separator: some View {
        Text(verbatim: "·")
            .accessibilityHidden(true)
    }
}

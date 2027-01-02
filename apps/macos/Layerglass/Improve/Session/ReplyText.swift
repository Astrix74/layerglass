// Displays the agent's reply in blocks. Code and tables appear in cards. Other blocks use the body font and the same
// line width as other body text.
import SwiftUI

/// A reply placed directly in the scroll view's column.
struct ReplyText: View {
    let blocks: [ReplyBlock]

    var body: some View {
        ForEach(blocks.indices, id: \.self) { index in
            view(blocks[index])
                .textSelection(.enabled)
                .frame(maxWidth: Layout.readableWidth, alignment: .leading)
                .padding(.top, index == 0 ? 0 : gap(blocks[index - 1], blocks[index]))
        }
    }

    /// Places list items closer together and leaves more space above headings.
    private func gap(_ above: ReplyBlock, _ block: ReplyBlock) -> CGFloat {
        switch (above, block) {
        case (.item, .item): Layout.tightSpacing
        case (_, .heading): Layout.headerGap + Layout.rowSpacing
        default: Layout.headerGap
        }
    }

    /// Each block kind has its own font, indentation, and background.
    @ViewBuilder private func view(_ block: ReplyBlock) -> some View {
        switch block {
        case .text(let text): Text(text)
        case .heading(let text): Text(text).font(.headline)
        case .item(let text, let marker, let depth):
            HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                Text(verbatim: marker ?? "").monospacedDigit().foregroundStyle(.supportingText)
                    .frame(minWidth: Layout.importIndent, alignment: .leading)
                Text(text)
            }
            .padding(.leading, CGFloat(depth) * Layout.importIndent)
        case .quote(let text):
            Text(text).foregroundStyle(.supportingText)
                .padding(.leading, Layout.importIndent)
                .overlay(alignment: .leading) { Capsule().fill(.quaternary).frame(width: Layout.tightSpacing / 2) }
        case .code(let code): VStack(spacing: 0) { MonospacedText(pieces: TextPieces.split(code)) }
        case .table(let rows): table(rows)
        case .rule: Divider()
        }
    }

    /// Sizes columns to fit their contents and wraps text within cells when space runs out.
    private func table(_ rows: [[AttributedString]]) -> some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: Layout.headerGap, verticalSpacing: Layout.rowSpacing) {
            ForEach(rows.indices, id: \.self) { row in
                GridRow {
                    ForEach(rows[row].indices, id: \.self) { column in
                        Text(rows[row][column]).fontWeight(row == 0 ? .semibold : nil)
                    }
                }
            }
        }
        .padding(.horizontal, Layout.cardPadding)
        .padding(.vertical, Layout.cardRowPadding)
        .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
    }
}

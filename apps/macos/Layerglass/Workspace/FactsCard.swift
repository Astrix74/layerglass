// A key-value table shared by detail and summary views. Callers supply display labels and values. Each module handles
// its own source actions.

import SwiftUI

/// A facts card in the detail column. The system's `Grid` layout arranges the `FactRow` entries in two columns so every
/// label has the same width and all values start at the same position.
struct FactsCard<Content: View>: View {
    @ViewBuilder let content: () -> Content

    /// Lays out the field labels and values supplied by the parent in a single grid.
    var body: some View {
        Grid(
            alignment: .topLeading, horizontalSpacing: Layout.factColumnGap,
            verticalSpacing: Layout.factRowGap
        ) {
            content()
        }
        .padding(.horizontal, Layout.cardPadding)
        .padding(.vertical, Layout.cardPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
    }
}

/// One row in the `FactsCard` table, with a label on the left and its value on the right.
struct FactRow<Value: View>: View {
    /// The text in the left column.
    let label: String
    @ViewBuilder let value: () -> Value

    /// Aligns the field name with the first line of the value and lets multiline values grow downward.
    var body: some View {
        // Values can span several lines or contain nested lists. Top-align the column so the label always lines up with
        // the first item. https://developer.apple.com/documentation/swiftui/gridrow/init(alignment:content:)
        GridRow {
            Text(verbatim: label)
                .foregroundStyle(.supportingText)
                // Right-align the entire label column so each label sits next to its value.
                .gridColumnAlignment(.trailing)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                value()
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

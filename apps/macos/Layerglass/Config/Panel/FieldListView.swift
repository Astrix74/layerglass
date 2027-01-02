// Shows the declared fields and values from the snapshot on a detail card. Includes descriptions from the catalog when
// available and keeps declared fields that have no effect in this scope.

import SwiftUI

/// A card for the fields. Shows nothing when there are none.
struct FieldListView: View {
    /// The declared fields.
    let fields: [Field]
    /// The kind of item that declares these fields. Together with the tool, it determines which field table to consult.
    let owner: FieldOwner
    /// The tool the item belongs to.
    let tool: ToolId
    /// The card title. Configuration bundled with a plugin gets its own title. Other items use the fields title.
    var title: LocalizedStringKey = "Fields"

    /// Creates a card when native fields are present, preserving each name and value.
    var body: some View {
        if !fields.isEmpty {
            Card {
                Text(title)
                    .font(.headline)
            } content: {
                // Stack each field's name, full value, source, and description vertically. Nested values expand one
                // level at a time.
                VStack(alignment: .leading, spacing: Layout.factRowGap + Layout.tightSpacing) {
                    ForEach(Array(fields.enumerated()), id: \.offset) { _, field in
                        VStack(alignment: .leading, spacing: Layout.titleGap) {
                            Text(verbatim: field.name)
                                .font(.callout.monospaced())
                                .foregroundStyle(.supportingText)
                                .textSelection(.enabled)
                            ValueView(value: field.value)
                            // When the entire value is written on one line, the last entry already shows this location.
                            if field.value.entries.last?.written != field.value.written {
                                ValueSource(written: field.value.written)
                            }
                            if let ignored = field.ignored {
                                Text(verbatim: ignored.reason)
                                    .font(.callout)
                                    .foregroundStyle(.orange)
                            }
                            if let sentence = tool.sentence(forField: field.name, of: owner) {
                                Text(verbatim: sentence)
                                    .font(.callout)
                                    .foregroundStyle(.supportingText)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
                .padding(Layout.cardPadding)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

}

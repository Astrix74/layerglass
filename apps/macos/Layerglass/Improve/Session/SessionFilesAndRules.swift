// The other two session views show changed files and loaded rules. Clicking a row opens its content in the detail
// column.
import SwiftUI

/// Files changed in this session, in order of first edit.
struct ChangedFiles: View {
    let session: OpenedSession
    let files: [SessionFile]

    /// Omits files the record doesn't mention.
    var body: some View {
        if files.isEmpty {
            ImproveNotice("No file changes recorded", symbol: "doc")
        } else {
            ForEach(files.indices, id: \.self) { index in
                let file = files[index]
                let item = SessionPanelItem.file(UInt32(index))
                PanelRow(selected: session.panel == item, identifier: "file:\(file.path)") {
                    session.panel = item
                } content: {
                    Text(verbatim: file.path)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: Layout.rowSpacing)
                    if file.deleted {
                        SessionTag(text: String(localized: "Deleted"))
                    } else if file.created {
                        SessionTag(text: String(localized: "New"))
                    }
                    LineChange(added: file.added, removed: file.removed)
                    Text("\(file.steps.count) changes")
                        .font(.callout)
                        .foregroundStyle(.supportingText)
                        .fixedSize()
                }
                .cardSlice(first: index == 0, last: index == files.count - 1)
            }
        }
    }
}

/// Rule files the session record explicitly says were loaded and whether they match the current files.
struct LoadedRules: View {
    let session: OpenedSession
    let rules: [SessionRule]

    var body: some View {
        if rules.isEmpty {
            ImproveNotice("No loaded rules recorded", symbol: "doc.text")
        } else {
            ForEach(rules, id: \.number) { rule in
                let item = SessionPanelItem.rule(rule.number)
                PanelRow(selected: session.panel == item, identifier: "rule:\(rule.path)") {
                    session.panel = item
                } content: {
                    Text(verbatim: rule.path)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: Layout.rowSpacing)
                    SessionTag(text: rule.now.label, tint: rule.now == .changed || rule.now == .missing ? .orange : .secondary)
                }
                .cardSlice(first: rule.number == rules.first?.number, last: rule.number == rules.last?.number)
            }
        }
    }
}

/// A row that opens its contents in the detail column when clicked.
private struct PanelRow<Content: View>: View {
    let selected: Bool
    let identifier: String
    let open: () -> Void
    @ViewBuilder let content: Content

    /// Makes the entire row clickable and combines its contents into one VoiceOver announcement.
    var body: some View {
        Button(action: open) {
            CardRow {
                HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) { content }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .clickableRow(selected: selected)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }
}

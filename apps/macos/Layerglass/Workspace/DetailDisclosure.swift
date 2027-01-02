// Hooks, MCP, and code intelligence share this disclosure control. The system control limits clicks to the arrow and
// may pass its identifier to documentation links in the expanded content. A separate system button makes the whole row
// clickable and leaves each revealed control free to handle its own action.

import SwiftUI

/// Labels the group with `title` and assigns `identifier` to the disclosure button. Starts collapsed unless the caller
/// supplies an expanded state.
struct DetailDisclosure<Content: View>: View {
    /// The title in the interface language.
    let title: String
    /// The button ID used by accessibility features and UI tests.
    let identifier: String
    /// Pages that need to remember the expansion state store it themselves. Other pages collapse the group when the
    /// user leaves.
    var expanded: Binding<Bool>?
    /// The description or command displayed when expanded.
    @ViewBuilder let content: () -> Content
    @State private var local = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Always shows the title supplied by the caller. Clicking to expand reveals the corresponding description or full
    /// command.
    var body: some View {
        let expanded = self.expanded ?? $local
        let open = expanded.wrappedValue
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            Button {
                Motion.moving(reduce: reduceMotion) { expanded.wrappedValue.toggle() }
            } label: {
                HStack(spacing: Layout.tightSpacing) {
                    DisclosureArrow(open: open)
                    Text(verbatim: title)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .revealedByFocus()
            .accessibilityValue(open ? Text("Expanded") : Text("Collapsed"))
            .accessibilityIdentifier(identifier)
            if open {
                content().transition(Motion.rowInOut)
            }
        }
    }
}

/// The arrow at the start of an expandable row. The enclosing button announces the expansion state.
struct DisclosureArrow: View {
    let open: Bool
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        Image(systemName: "chevron.right")
            .rotationEffect(.degrees(open ? 90 : 0))
            .animation(reduced ? nil : Motion.move, value: open)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .frame(width: Layout.disclosureWidth)
            .accessibilityHidden(true)
    }
}

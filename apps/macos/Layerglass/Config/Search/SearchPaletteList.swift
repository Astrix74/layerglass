// `SearchPalette` builds the ⌘K results panel from group titles, a usage hint for an empty query, and selectable rows.

import SwiftUI

/// A search result group title, such as "Configuration" or "Text in files".
struct GroupTitle: View {
    /// The group name.
    let text: String

    var body: some View {
        Text(verbatim: text)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.supportingText)
            .padding(.horizontal, Layout.searchRowPadding)
            .padding(.top, Layout.searchRowPadding)
            .padding(.bottom, Layout.titleGap)
    }
}

/// A usage hint shown when the search field is empty, with a small gap below recently opened pages.
struct Tip: View {
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.searchRowPadding) {
            Text(
                "Search names, file names, paths, settings keys and text in files. A wrong letter or two still finds it. Add a word like mcp, skills or codex to look only there."
            )
            .font(.callout)
            .foregroundStyle(.supportingText)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, Layout.searchRowPadding)
        .padding(.top, Layout.rowSpacing)
    }
}

/// A selectable search row. The selected row uses the accent color. Hovering adds a light gray background without
/// changing the selection. Clicking opens the row. If the pointer rests over a result while the user types, Return
/// still opens the best match.
struct PaletteRow<Label: View>: View {
    /// Whether this row is selected.
    let selected: Bool
    @ViewBuilder let label: () -> Label
    /// The action to run on click.
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            label()
                .padding(.horizontal, Layout.searchRowPadding)
                .frame(maxWidth: .infinity, minHeight: Layout.searchRowHeight, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(background, in: RoundedRectangle(cornerRadius: Layout.searchRowCornerRadius))
        // Only color distinguishes the selection visually. Tell VoiceOver which row is selected so users can hear what
        // Return will open.
        .accessibilityAddTraits(selected ? .isSelected : [])
        .onHover { hovering = $0 }
    }

    /// Uses the accent color for selection, the system's quaternary style for hover and no background otherwise.
    private var background: AnyShapeStyle {
        if selected { return AnyShapeStyle(Color.accentColor) }
        return hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear)
    }
}

extension String {
    /// The text without leading or trailing whitespace. Spaces alone count as empty input.
    var trim: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}

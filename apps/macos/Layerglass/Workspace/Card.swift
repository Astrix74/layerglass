// A card groups rows on a rounded background that floats above the gray page. An optional title sits above the card.
// Each row has vertical padding to separate it from its neighbors without divider lines. Clickable rows get a rounded
// background on hover or selection. The named color asset `Color.card` has light and dark variants. Tool pages, project
// pages, Overview, and the detail column all use cards.

import SwiftUI

/// A card with a title above it and rows inside.
struct Card<Title: View, Content: View>: View {
    /// The title above the card. Pass `EmptyView` for a card without a title.
    @ViewBuilder let title: () -> Title
    /// The rows in the card. Each is usually a `CardRow`.
    @ViewBuilder let content: () -> Content

    /// Lays out the title and content separately to keep spacing consistent across categories.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.cardTitleGap) {
            title()
                .padding(.horizontal, Layout.cardPadding)
            VStack(alignment: .leading, spacing: 0) {
                content()
            }
            // Add a little padding at the top and bottom so the first and last row backgrounds stay clear of the card's
            // edges.
            .padding(.vertical, Layout.cardInset)
            .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
            // The card's height changes with each frame as it expands or collapses. Clip the content to the changing
            // height so it never draws outside the card. Leave room on all sides for the keyboard focus ring.
            .clipShape(Rectangle().inset(by: -Layout.cardInset))
        }
    }
}

extension Card where Title == EmptyView {
    /// Creates a card without a title.
    init(@ViewBuilder content: @escaping () -> Content) {
        self.init(title: { EmptyView() }, content: content)
    }
}

extension View {
    /// Gives a card row a rounded background for selection, hover, and the brief highlight after a change. Like a
    /// selection in a system list, it sits slightly inside the edges.
    func rowBackground(_ color: Color) -> some View {
        background(
            RoundedRectangle(cornerRadius: Layout.rowCornerRadius)
                .fill(color)
                .padding(.horizontal, Layout.cardInset)
        )
    }

    /// Highlights the row immediately and fades the highlight out when `on` returns to `false`. This draws attention to
    /// recent configuration changes and destinations the user jumps to from elsewhere.
    func flashing(_ on: Bool) -> some View {
        rowBackground(on ? Color.yellow.opacity(Layout.flashTint) : .clear)
            .animation(on ? nil : Motion.flashFade, value: on)
    }

    /// Gives a clickable card row a faint background on hover. When `selected`, the row uses the accent color and tells
    /// VoiceOver it is open.
    func clickableRow(selected: Bool = false) -> some View {
        modifier(ClickableRow(selected: selected))
    }
}

/// Draws the background of a clickable row. Keeping hover state here avoids recomputing the row's content when the
/// pointer enters or leaves.
private struct ClickableRow: ViewModifier {
    /// Whether this row is currently open.
    let selected: Bool
    @State private var hovering = false

    /// Animates only the row background on selection so the table layout and text stay fixed during the fade. Rows
    /// respond to hover immediately as they scroll past the pointer.
    func body(content: Content) -> some View {
        content
            .background {
                RoundedRectangle(cornerRadius: Layout.rowCornerRadius)
                    .fill(color)
                    .padding(.horizontal, Layout.cardInset)
                    .animation(Motion.state, value: selected)
            }
            .onHover { hovering = $0 }
            .revealedByFocus()
            .accessibilityAddTraits(selected ? .isSelected : [])
    }

    /// Selection takes precedence over hover. The background is clear when neither applies.
    private var color: Color {
        if selected { return Color.accentText.opacity(Layout.selectedTint) }
        return hovering ? Color.primary.opacity(Layout.hoverTint) : .clear
    }
}

/// A row that spans the card's full width and uses the card's padding on all sides.
struct CardRow<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View {
        content()
            .padding(.horizontal, Layout.cardPadding)
            .padding(.vertical, Layout.cardRowPadding)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

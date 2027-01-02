// Scroll along with keyboard focus as the user presses Tab. The system doesn't scroll SwiftUI scroll views when focus
// moves, and only rendered rows in a lazy list enter the tab order. Revealing the current row and its neighbors lets
// Tab reach rows that were offscreen.

import SwiftUI

extension View {
    /// Scrolls this row or control and its neighbors above and below into view when focus enters it.
    func revealedByFocus() -> some View {
        modifier(FocusRevealed())
    }

    /// As soon as an action reveals content that might lie outside the window, scrolls it into view. Scrolls again when
    /// `content` changes and leaves the position alone on other updates.
    func revealedOnArrival(of content: some Hashable) -> some View {
        background { Revealer().id(content).accessibilityHidden(true) }
    }
}

/// Adds a view for scrolling only while focus is inside the row. Unfocused rows get no extra system views.
private struct FocusRevealed: ViewModifier {
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        content
            .focused($focused)
            .background { if focused { Revealer().accessibilityHidden(true) } }
    }
}

/// Uses AppKit for precise scrolling because `ScrollViewProxy` can only bring the whole item just into view, leaving no
/// room for neighboring rows.
private struct Revealer: NSViewRepresentable {
    func makeNSView(context: Context) -> RevealingView { RevealingView() }
    func updateNSView(_ view: RevealingView, context: Context) {}
}

/// Scrolls once after the first layout and doesn't follow subsequent content movement.
private final class RevealingView: NSView {
    private var revealed = false

    override func layout() {
        super.layout()
        guard !revealed, window != nil, !bounds.isEmpty else { return }
        revealed = true
        reveal(bounds.insetBy(dx: 0, dy: -Layout.focusMargin))
    }

    /// Handles only scrolling. Controls in front receive clicks.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

extension NSView {
    /// Scrolls each enclosing scroll view from the inside out to reveal `area`. Moves only as far as needed and leaves
    /// visible areas in place. The system's `scrollToVisible` scrolls only the nearest view, which can leave controls
    /// inside a horizontal scroll view out of sight.
    func reveal(_ area: NSRect) {
        var scroll = enclosingScrollView
        while let current = scroll, let document = current.documentView {
            document.scrollToVisible(convert(area, to: document))
            scroll = current.enclosingScrollView
        }
    }
}

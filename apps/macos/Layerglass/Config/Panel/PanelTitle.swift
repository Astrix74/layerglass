// The detail title reports its position to the detail column. The header keeps the name visible once the title scrolls
// out of view. Users can expand long descriptions.

import SwiftUI

/// The name to show in the detail column header only after the title scrolls out of view.
struct ScrolledTitle: Equatable {
    /// The name to display.
    let name: String
    /// Whether the name comes verbatim from the file and uses a monospaced font.
    let mono: Bool

    /// Moves the title to the header only when its midpoint scrolls above the reading area. Ignores horizontal clipping
    /// during slide-in and resizing.
    nonisolated static func passedTop(_ frame: CGRect) -> Bool {
        frame.height > 0 && frame.midY < 0
    }
}

/// Relays the name from the detail title to the column header when the title scrolls out of view. `PanelView` owns this
/// state and passes it to child views through the environment.
@MainActor @Observable final class PanelTitleState {
    /// The title that scrolled out of view, or `nil` while it's visible.
    var scrolled: ScrolledTitle?
}

/// The detail title shows the name followed by an optional tag. The description below comes from the catalog or the
/// item itself. Key names and commands use a monospaced font.
struct DetailTitle: View {
    /// The name to display.
    let name: String
    /// Whether the name comes verbatim from the file and uses a monospaced font.
    var mono = false
    /// The tag after the name, such as "In use".
    var tag: RowTag? = nil
    /// The description below the name, such as a settings key explanation or a skill's description.
    var note: String? = nil
    /// Tells the detail column header whether the title has scrolled out of view.
    @Environment(PanelTitleState.self) private var shown

    /// Updates the header name based on the title's position and displays metadata and a description.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                Text(verbatim: name)
                    .font(mono ? .title2.monospaced().weight(.semibold) : .title2.weight(.semibold))
                    .textSelection(.enabled)
                if let tag {
                    TagView(tag: tag)
                }
            }
            .onGeometryChange(for: Bool.self) { proxy in
                ScrolledTitle.passedTop(proxy.frame(in: .scrollView(axis: .vertical)))
            } action: { pastTop in
                shown.scrolled = pastTop ? ScrolledTitle(name: name, mono: mono) : nil
            }
            // Clear the header when switching content removes this title.
            .onDisappear {
                if shown.scrolled?.name == name { shown.scrolled = nil }
            }
            if let note {
                NoteText(note: note)
            }
        }
    }
}

/// The description below the title. Initially shows only the first few lines of long descriptions, such as a skill's
/// description, so the location and fields stay in view. Clicking "More" expands the text.
private struct NoteText: View {
    /// The description text.
    let note: String
    @State private var expanded = false
    /// Whether any content overflows when collapsed. Even a long description may fit in a wide column.
    @State private var cut = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Collapses long descriptions by default and lets the user expand or collapse them.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.titleGap) {
            Text(verbatim: note)
                .foregroundStyle(.supportingText)
                .lineLimit(isLong && !expanded ? Layout.noteLines : nil)
                .fixedSize(horizontal: false, vertical: true)
                .background(alignment: .top) { if isLong, !expanded { measure } }
            if isLong, expanded || cut {
                Button {
                    Motion.moving(reduce: reduceMotion) { expanded.toggle() }
                } label: {
                    // Keep the two labels separate so each gets its own string table entry.
                    if expanded { Text("Less") } else { Text("More") }
                }
                .textAction()
                .font(.callout)
            }
        }
    }

    /// Lays out the full text behind the visible lines at the same width. A taller layout means the text doesn't fit.
    private var measure: some View {
        GeometryReader { shown in
            Text(verbatim: note)
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: Bool.self) { [height = shown.size.height] in
                    $0.size.height > height + 1
                } action: {
                    cut = $0
                }
        }
        .hidden().accessibilityHidden(true)
    }

    /// Measures description length in units half the width of a Chinese character. Wide characters count as two units
    /// and Latin letters as one, so Chinese and English descriptions truncate at roughly the same line count.
    private var isLong: Bool {
        // Count CJK characters and full-width symbols from 0x2E80 onward.
        let length = note.unicodeScalars.reduce(0) { $0 + ($1.value >= 0x2E80 ? 2 : 1) }
        return length > Layout.longNote
    }
}

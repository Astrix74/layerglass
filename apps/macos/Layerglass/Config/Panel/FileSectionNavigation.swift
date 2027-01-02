// File paging controls let users jump to either end of annotated configuration files and large files read on demand.
import SwiftUI

/// Shows the current section and passes the user's zero-based page selection to the reader.
struct FileSectionNavigation: View {
    /// The zero-based index of the current section.
    let index: Int
    /// The total number of accessible sections, which bounds jumps to the previous, next, and last sections.
    let count: Int
    /// Accepts a new valid section index.
    let select: (Int) -> Void

    /// Uses the current section index and total count to offer navigation to the first, adjacent, and last pages.
    var body: some View {
        HStack {
            Button("First section", systemImage: "backward.end") { select(0) }
                .disabled(index == 0).accessibilityIdentifier("file:section:first")
            Button("Previous section", systemImage: "chevron.left") { select(index - 1) }
                .disabled(index == 0).accessibilityIdentifier("file:section:previous")
            Text("Section \(index + 1) of \(count)").monospacedDigit()
            Button("Next section", systemImage: "chevron.right") { select(index + 1) }
                .disabled(index + 1 >= count).accessibilityIdentifier("file:section:next")
            Button("Last section", systemImage: "forward.end") { select(count - 1) }
                .disabled(index + 1 >= count).accessibilityIdentifier("file:section:last")
        }
        .labelStyle(.iconOnly)
        .revealedByFocus()
    }
}

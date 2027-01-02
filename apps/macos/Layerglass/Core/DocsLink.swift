// Buttons for opening official documentation. Ask the core whether the link points to official documentation for a
// registered tool (`isDocsLink`). Only then ask the system to open it in a browser. Reject all other links (see
// "Interface" in docs/security-model.md). The core never runs programs, so it opens nothing itself.

import AppKit
import SwiftUI

/// A button styled as a link to an official documentation page. Hovering shows the full URL.
struct DocsLink<Label: View>: View {
    /// The page to open.
    let url: String
    /// Preserves the button text's own color. When the whole description is clickable, the sentence stays gray and only
    /// the trailing arrow uses the accent color.
    var quiet = false
    @ViewBuilder let label: () -> Label

    /// Displays the official link in the chosen regular or secondary style and passes the request to open it to the
    /// system.
    var body: some View {
        if quiet {
            Button(action: open, label: label)
                .buttonStyle(.plain)
                .pointerStyle(.link)
                .revealedByFocus()
                .help(url)
        } else {
            Button(action: open, label: label)
                .actionLink()
                .help(url)
        }
    }

    /// Opens the link only if it points to official documentation.
    private func open() {
        guard isDocsLink(url: url), let page = URL(string: url) else { return }
        NSWorkspace.shared.open(page)
    }
}

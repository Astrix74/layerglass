// The top row of the detail column has a back button on the left, module content in the middle, and fill and close
// buttons on the right. All modules share the same detail buttons and shortcuts.

import SwiftUI

/// Esc and the close button share one action. By default they restore a manually filled column first when space allows.
struct PanelBar<Middle: View>: View {
    /// Returns to the previous item in the detail column. If there is none, the value is `nil` and the button stays
    /// hidden.
    let back: (() -> Void)?
    /// A keyboard shortcut can retain an earlier action, so it reads the latest fill state through the binding when
    /// pressed.
    @Binding var filled: Bool
    /// The window is too narrow for both columns. Hide the fill and restore button. When the window widens, return the
    /// column to the right unless the user chose to fill the window.
    @Binding var squeezed: Bool
    /// A discussion goes straight back to the card, even after the user fills the window.
    var restoreOnClose = true
    /// Closes the detail column and gives the main column all available width.
    let close: () -> Void
    /// Content between the back and fill buttons, arranged from left to right.
    @ViewBuilder let middle: Middle

    /// Each icon-only button has its own accessible name because VoiceOver doesn't read the hover tooltip.
    var body: some View {
        let fillName = filled ? String(localized: "Restore") : String(localized: "Fill the window")
        HStack(alignment: .center, spacing: Layout.rowSpacing) {
            if let back {
                Button(action: back) {
                    Image(systemName: "chevron.backward").panelIcon()
                }
                .help(String(localized: "Back to the previous one"))
                .accessibilityLabel(Text("Back to the previous one"))
                .panelButton()
                .accessibilityIdentifier("panel:back")
            }
            middle
            if !squeezed {
                Button {
                    filled.toggle()
                } label: {
                    Image(
                        systemName: filled
                            ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right"
                    )
                    .panelIcon()
                }
                .panelButton()
                .accessibilityIdentifier("panel:fill")
                .help(fillName)
                .accessibilityLabel(Text(verbatim: fillName))
            }
            Button {
                if restoreOnClose, filled, !squeezed { filled = false } else { close() }
            } label: {
                Image(systemName: "xmark").panelIcon()
            }
            .panelButton()
            .accessibilityIdentifier("panel:close")
            .keyboardShortcut(.cancelAction)
            .help(String(localized: "Close (Esc)"))
            .accessibilityLabel(Text("Close (Esc)"))
        }
        .padding(.horizontal, Layout.panelPadding)
        .padding(.vertical, Layout.rowSpacing)
    }
}

private extension View {
    /// A large circular system button with an always-visible background and a hit area that matches its visible size.
    func panelButton() -> some View {
        buttonStyle(.bordered).buttonBorderShape(.circle).controlSize(.extraLarge)
    }

    /// Places icons of different widths in equal squares so the circular buttons are the same size.
    func panelIcon() -> some View { frame(width: Layout.panelIconSize, height: Layout.panelIconSize) }
}

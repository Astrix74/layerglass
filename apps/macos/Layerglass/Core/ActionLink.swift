// Repeatedly creating system link buttons in an AppKit window adds style observers. Keep the response and focus
// behavior of `Button`, use SwiftUI only to draw the system link color, and expose the action as a link to
// accessibility services.
import SwiftUI

extension View {
    /// Expanding, verifying, and ending inspection are button actions. They keep the button accessibility role even in
    /// the accent color.
    func textAction() -> some View {
        buttonStyle(.plain).foregroundStyle(Color.accentText).revealedByFocus()
    }

    /// Styles links to sources, references, and documentation only. Each button still validates its own destination.
    func actionLink() -> some View {
        buttonStyle(.plain)
            .foregroundStyle(Color(nsColor: .linkColor))
            .pointerStyle(.link)
            .accessibilityRemoveTraits(.isButton)
            .accessibilityAddTraits(.isLink)
            .revealedByFocus()
    }
}

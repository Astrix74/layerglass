// A trailing arrow indicates that clicking the row navigates elsewhere. Rows that expand in place use
// `DetailDisclosure`.
import SwiftUI

/// VoiceOver already identifies the row as a button, so it skips the arrow.
struct ForwardArrow: View {
    var body: some View {
        Image(systemName: "chevron.forward")
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .accessibilityHidden(true)
    }
}

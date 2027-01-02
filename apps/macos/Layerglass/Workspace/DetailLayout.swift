// Configuration and Sessions share the detail column's body layout and its action for filling the window. Each page
// manages its own header and scroll position.
import SwiftUI

/// The state of a single width change, shared by the main viewport and the detail body.
@MainActor @Observable final class DetailMotion {
    private(set) var widening = false
    @ObservationIgnored private var generation = 0

    /// When the user toggles the width repeatedly, only the last fill or restore operation can release the width
    /// constraint.
    func fill(_ filled: Binding<Bool>, to value: Bool, reduceMotion: Bool) {
        guard value != filled.wrappedValue else { return }
        guard !reduceMotion else {
            stop()
            filled.wrappedValue = value
            return
        }
        generation += 1
        let current = generation
        widening = true
        withAnimation(Motion.move) {
            filled.wrappedValue = value
        } completion: {
            if self.generation == current { self.widening = false }
        }
    }

    /// Invalidates any unfinished animation when the detail view leaves the viewport.
    func stop() {
        generation += 1
        widening = false
    }
}

/// Wraps text at the full viewport width while filling or restoring the detail column. During a drag, keeps the
/// starting width to avoid laying out long files on every frame.
struct DetailLayout: ViewModifier {
    let fullWidth: CGFloat
    let motion: DetailMotion
    let draggingWidth: CGFloat?
    let reduceMotion: Bool

    /// Lets the header button and keyboard shortcut toggle the width through the same binding.
    func filling(_ filled: Binding<Bool>) -> Binding<Bool> {
        Binding(get: { filled.wrappedValue }, set: { motion.fill(filled, to: $0, reduceMotion: reduceMotion) })
    }

    /// Allows the outer frame to shrink to zero and clips any text that extends past the right edge of the detail
    /// column.
    func body(content: Content) -> some View {
        content
            .frame(width: draggingWidth ?? (motion.widening ? fullWidth : nil), alignment: .leading)
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            .clipped()
    }
}

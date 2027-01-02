// Shows notices about file changes and read failures at the bottom of the current module.
import SwiftUI

/// Animates only the notice as it appears and disappears. If it disappears during navigation, the split view, sidebar,
/// and list still use the normal page transition transaction.
struct ChangeNotice: View {
    /// Observes notices only here so messages don't refresh the main window.
    let changes: Changes
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            if let notice = changes.notice {
                ChangeToast(notice: notice)
                    .padding(.bottom, Layout.toastBottom)
                    // Slide up from the bottom unless Reduce Motion is on, in which case just fade in and out.
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(reduceMotion ? nil : Motion.move, value: changes.notice)
    }
}

/// A symbol and a sentence on the system glass background at the bottom of the window. A green dot indicates a change
/// and a warning icon indicates a failure.
struct ChangeToast: View {
    /// The notice to display.
    let notice: Notice

    var body: some View {
        HStack(spacing: Layout.rowSpacing) {
            Group {
                if notice.isProblem {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .symbolRenderingMode(.multicolor)
                } else {
                    Circle()
                        .fill(.green)
                        .frame(width: Layout.toastDot, height: Layout.toastDot)
                }
            }
            .accessibilityHidden(true)
            Text(verbatim: notice.text)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .padding(.horizontal, Layout.toastPadding)
        .frame(height: Layout.toastHeight)
        .glassEffect(.regular, in: Capsule())
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("toast")
        // Announce the notice to VoiceOver users, including updated text if another file changes before the notice
        // disappears.
        .onAppear { AccessibilityNotification.Announcement(notice.text).post() }
        .onChange(of: notice) { AccessibilityNotification.Announcement(notice.text).post() }
    }
}

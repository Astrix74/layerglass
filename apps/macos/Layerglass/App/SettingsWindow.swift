// The Settings window has a fixed width and adjusts its height to fit the settings.
import AppKit

/// The app creates one Settings window and keeps it for reuse after it closes.
final class SettingsWindow: NSWindow {
    /// Fits the window to the settings, keeping the top edge fixed and animating the bottom edge. Excess content
    /// scrolls. The height limit allows at least the initial content height even if less space is available.
    func fit(_ height: CGFloat) {
        let bar = frame.height - contentLayoutRect.height
        let room = screen.map { frame.maxY - $0.visibleFrame.minY - bar } ?? .infinity
        let limit = max(Layout.settingsHeight, min(room, Layout.settingsMaxHeight))
        var next = frame
        next.size.height = min(height.rounded(.up), limit) + bar
        next.origin.y = frame.maxY - next.height
        // The previous animation may already be passing through the new target height. Set the height again even if it
        // matches so the new animation takes over.
        guard isVisible, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            setFrame(next, display: true)
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.moveSeconds
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            animator().setFrame(next, display: true)
        }
    }
}

extension Layout {
    /// The usual height of all settings. The window opens at this height and then adjusts to its actual content.
    static let settingsHeight: CGFloat = 335
    /// The maximum content height when the user adds many folders.
    fileprivate static let settingsMaxHeight: CGFloat = 560
}

// All interface animations are defined here once. They signal changes such as expanding and collapsing, selecting an
// item, replacing content, scrolling to a row, highlighting a changed file, or showing a message at the bottom. None
// are purely decorative. Only the highlight fades slowly. The other animations are short so users don't have to wait.
// When a page changes or the detail column opens, the content is readable from the first frame as it settles into
// place. See "Performance" in docs/testing.md for timing limits. With Reduce Motion enabled, pages and detail views
// switch immediately and other animations involving movement are skipped. Row fades and color changes remain because
// they don't cause dizziness. See "Motion" and "Accessibility" in Apple's Human Interface Guidelines.

import SwiftUI

/// Animations used throughout the interface.
enum Motion {
    /// Animates changes in position. Folders expand and collapse in the folder tree and "Source files". Clicking "More"
    /// expands a long description. The page scrolls to the row opened from search, messages rise from the bottom, and
    /// the detail column widens or narrows on fill or restore. A slight spring gives the motion a fast start and a
    /// gentle stop instead of a constant speed. One system animation drives both layout and content changes, reversing
    /// from the current position on repeated clicks.
    static let move = Animation.smooth(duration: moveSeconds, extraBounce: 0)
    /// AppKit moves the bottom edge of the Settings window over the same duration.
    static let moveSeconds = 0.24
    /// Only the incoming page settles gently into place. The previous page loses focus immediately.
    static let arrivalSeconds = 0.16
    /// How much a new page or detail column is faded at first. The content is readable from the first frame without
    /// waiting for the animation to settle.
    static let arrivalFade = 0.22
    /// Slides the detail column in from the right. The content starts at its final width so the text is readable from
    /// the first frame and doesn't reflow on every frame.
    static let panel = Animation.smooth(duration: 0.18, extraBounce: 0)
    /// The delay before showing that a read is still in progress. Local files usually load in tens of milliseconds, so
    /// an earlier indicator would just flash.
    static let patience: Duration = .milliseconds(150)
    /// Animates only the color change when a row is selected or deselected. Hover changes the color immediately without
    /// this animation.
    static let state = Animation.easeOut(duration: 0.12)
    /// Briefly highlights a changed file's row and slowly fades the highlight. This is the only slow animation so users
    /// have time to see which row changed.
    static let flashFade = Animation.easeOut(duration: flashFadeSeconds)

    /// Uses the parent's layout animation for expansion. Child rows change only their opacity.
    @MainActor static var rowInOut: AnyTransition { .opacity }

    /// How long the page width must stay unchanged before scrolling to a target. Wait longer than a typical frame
    /// interval so successive layout changes can settle.
    static let still: Duration = .milliseconds(60)
    /// How long a changed row stays highlighted before the fade starts. The highlight and fade together last 1.8
    /// seconds.
    static let flashHoldSeconds: Double = 0.5
    /// The time it takes the highlight on a changed row to fade.
    static let flashFadeSeconds: Double = 1.3
    /// How long a message stays at the bottom.
    static let toastSeconds: Double = 2.8
    /// How long a failure message stays at the bottom. The user doesn't expect it and needs enough time to read it.
    static let problemToastSeconds: Double = 6

    /// Applies a change that moves content. If `reduce` indicates that Reduce Motion is on, applies the change
    /// immediately without animation.
    @MainActor static func moving(reduce: Bool, _ change: () -> Void) {
        if reduce {
            change()
        } else {
            withAnimation(move, change)
        }
    }
}

/// Animates only the incoming page when the user switches pages. Avoids taking a snapshot of the old content and skips
/// transitions on background refreshes.
private struct PageArrival<Value: Equatable & Sendable>: ViewModifier {
    let value: Value
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        let distance: CGFloat = reduced ? 0 : Layout.tightSpacing
        let fade = reduced ? 0 : Motion.arrivalFade
        content.keyframeAnimator(initialValue: CGFloat.zero, trigger: value) { view, amount in
            view.opacity(1 - Double(amount) * fade)
                .offset(y: amount * distance)
        } keyframes: { _ in
            MoveKeyframe(CGFloat(1))
            CubicKeyframe(CGFloat.zero, duration: Motion.arrivalSeconds)
        }
    }
}

/// Slides the detail column in gently on open and frees its space immediately on close.
private struct PanelArrival: ViewModifier {
    let open: Bool
    /// Navigation from search and Sharing must reach the destination immediately without animation.
    let immediate: Bool
    @State private var arrived = false
    @Environment(\.accessibilityReduceMotion) private var reduced

    func body(content: Content) -> some View {
        content
            .offset(x: arrived || reduced ? 0 : Layout.panelArrival)
            .opacity(arrived || reduced ? 1 : 1 - Motion.arrivalFade)
            .onChange(of: open, initial: true) {
                if open && !immediate && !reduced {
                    withAnimation(Motion.panel) { arrived = true }
                } else {
                    arrived = open
                }
            }
    }
}

/// Reserves space immediately and reveals the content after a short delay.
private struct LateAppearance: ViewModifier {
    @State private var late = false

    func body(content: Content) -> some View {
        content.opacity(late ? 1 : 0).task {
            try? await Task.sleep(for: Motion.patience)
            withAnimation(Motion.state) { late = true }
        }
    }
}

extension View {
    /// The slide-in animation for the detail column.
    func panelArrival(open: Bool, immediate: Bool) -> some View {
        modifier(PanelArrival(open: open, immediate: immediate))
    }

    /// Delays messages about reads in progress so they never appear for fast reads.
    func appearsLate() -> some View { modifier(LateAppearance()) }

    /// Transitions only the page content, preserving scroll position and focus.
    func pageArrival<Value: Equatable & Sendable>(when value: Value) -> some View {
        modifier(PageArrival(value: value))
    }
}

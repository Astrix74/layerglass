// Session selection shortcuts apply only to the list in the current window. The bottom bar uses the safe area to leave
// room for the last row.
import SwiftUI

/// Sessions selected for this review. Takes no space in the scroll view when hidden.
struct SelectedSessions: View {
    @Environment(ImproveModel.self) private var model

    var body: some View {
        HStack(spacing: Layout.headerGap) {
            Text("\(model.listing.selected.count) selected")
                .fontWeight(.medium).accessibilityIdentifier("sessions:selected")
            Button("Clear") { model.listing.clearSelection() }
                .textAction().accessibilityIdentifier("sessions:clear")
            Spacer()
            ReviewButton()
        }
        .padding(.horizontal, Layout.cardPadding)
        .frame(maxWidth: Layout.pageWidth)
        .padding(.horizontal, Layout.pagePadding)
        .padding(.vertical, Layout.cardRowPadding)
        .frame(maxWidth: .infinity)
        .background(Color.card)
        .overlay(alignment: .top) { Divider() }
        // Have VoiceOver follow the screen from top to bottom, reading the list before this bar.
        .accessibilityElement(children: .contain)
        .accessibilitySortPriority(-1)
    }
}

/// The list, sidebar, and details can each have focus. Limits page shortcuts to the hosting window and removes the
/// listener when the view leaves.
struct SessionKeys: NSViewRepresentable {
    /// The step just opened in the detail column. After a step change, the sidebar releases the arrow keys.
    var opened: UInt32?
    let handle: (NSEvent) -> Bool
    @Environment(ImproveModel.self) private var model

    /// Receives keystrokes only while the page is visible in a window.
    func makeNSView(context: Context) -> KeyView { KeyView() }

    /// Makes key handling use the current page state.
    func updateNSView(_ view: KeyView, context: Context) {
        // Keystrokes still go to the main window while the popover is open, so check the popover on every event.
        view.handle = { [model, handle] event in !model.choosingScope && handle(event) }
        view.opened = opened
    }

    /// Leaves unhandled keystrokes available to system text editing and other windows as usual.
    final class KeyView: NSView {
        var handle: ((NSEvent) -> Bool)?
        var opened: UInt32? { didSet { if opened != oldValue { leaveSidebar() } } }
        private var monitor: Any?

        /// Focus may still be on the sidebar list after the user clicks a step to open it.
        private func leaveSidebar() {
            if opened != nil, window?.firstResponder is NSTableView { window?.makeFirstResponder(nil) }
        }

        /// Whether the input method is still composing text. All keystrokes belong to it until composition ends.
        private static func isComposing(_ window: NSWindow) -> Bool {
            (window.firstResponder as? NSTextView)?.hasMarkedText() == true
        }

        /// Removes the old listener when the view changes windows or leaves the window.
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            leaveSidebar()
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window, window.isKeyWindow, event.window === window, !Self.isComposing(window)
                else { return event }
                return handle?(event) == true ? nil : event
            }
        }
    }
}

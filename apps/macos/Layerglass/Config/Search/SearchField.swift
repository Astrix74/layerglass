// The search overlay's single-line field uses the public NSCell editor interface to isolate input method sessions. The
// native field still handles the keyboard, selection, and VoiceOver.
import SwiftUI

/// Restores focus on open and after a scope change. SearchPalette alone manages the query, results, and asynchronous
/// tasks.
struct SearchField: NSViewRepresentable {
    /// The native editor reports changes only to the current search.
    @Binding var text: String
    /// Ignores late keyboard and editing notifications once the overlay closes.
    let active: Bool
    /// Distinguishes input sessions across closing and reopening. Changing search scope keeps the same session.
    let session: Int
    /// Responds only to new focus requests within a query so result updates don't repeatedly select the text.
    let focusRequest: Int
    /// Changes automatic checking options only during active editing.
    let checks: SearchTextChecks
    /// Routes the Up and Down arrow keys to the search results.
    let move: (Int) -> Void
    /// Opens the selected item on Return.
    let submit: () -> Void
    /// Returns to the previous workspace on Esc.
    let cancel: () -> Void

    /// SwiftUI controls the delegate's lifetime because AppKit holds only a weak reference.
    func makeCoordinator() -> Coordinator { Coordinator() }

    /// Preserves the native text field's role, accessible name, and localized placeholder.
    func makeNSView(context: Context) -> NSTextField {
        let field = NSTextField(frame: .zero)
        field.cell = SearchCell(textCell: "")
        field.isEditable = true
        field.isSelectable = true
        field.isBordered = false
        field.isBezeled = false
        field.drawsBackground = false
        // The field has no border of its own. SearchPalette draws focus around the entire search area to avoid a double
        // focus ring.
        field.focusRingType = .none
        field.usesSingleLineMode = true
        field.font = .preferredFont(forTextStyle: .title2)
        field.placeholderString = String(localized: "Search names, files, paths, settings keys, text in files…")
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setAccessibilityLabel(String(localized: "Search"))
        field.setAccessibilityIdentifier("search:field")
        field.delegate = context.coordinator
        return field
    }

    /// Synchronizes text only on clear or reopen. Leaves the native selection and spelling state untouched during
    /// composition.
    func updateNSView(_ field: NSTextField, context: Context) {
        let bridge = context.coordinator
        // Closing and reopening can share a single view update with no inactive frame in between.
        if let previous = bridge.current, previous.session != session {
            bridge.current = nil
            previous.checks.finish()
            bridge.finish(field)
        }
        bridge.current = self
        guard active else {
            bridge.finish(field)
            return
        }
        let began = bridge.focus != focusRequest
        if began, field.stringValue != text { field.stringValue = text }
        guard began, focusRequest != 0, let window = field.window, !field.isHiddenOrHasHiddenAncestor else { return }
        if field.currentEditor() != nil || window.makeFirstResponder(field) { bridge.focus = focusRequest }
    }

    /// Releases callbacks on window close so the query isn't retained even if there's no further update.
    static func dismantleNSView(_ field: NSTextField, coordinator: Coordinator) {
        field.delegate = nil
        coordinator.finish(field)
        coordinator.current = nil
    }

    /// The text field itself needs no knowledge of the search scope or snapshot.
    @MainActor final class Coordinator: NSObject, NSTextFieldDelegate {
        var current: SearchField?
        /// The last focus request delivered.
        var focus: Int?

        /// Returns the editor, then clears old input without starting another search.
        func finish(_ field: NSTextField) {
            guard focus != nil || !field.stringValue.isEmpty || (field.cell as? SearchCell)?.editor != nil else { return }
            focus = nil
            current?.checks.finish()
            (field.cell as? SearchCell)?.endSearch()
            field.stringValue = ""
        }

        /// Routes typing and pasting from the native editor through the same binding.
        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField, let current, current.active else { return }
            if let editor = field.currentEditor() as? SearchEditor { current.checks.begin(editor) }
            current.text = field.stringValue
        }

        /// Restores automatic checking options when the field loses focus.
        func controlTextDidEndEditing(_ notification: Notification) {
            guard let field = notification.object as? NSTextField, let editor = (field.cell as? SearchCell)?.editor else { return }
            current?.checks.restore(editor)
        }

        /// Gives input candidates priority. Handles only search navigation keys and leaves other editing commands to
        /// the native responder chain.
        func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
            guard let current, current.active, textView === (control.cell as? SearchCell)?.editor,
                !textView.hasMarkedText()
            else { return false }
            switch command {
            case #selector(NSResponder.moveUp(_:)): current.move(-1)
            case #selector(NSResponder.moveDown(_:)): current.move(1)
            case #selector(NSResponder.insertNewline(_:)): current.submit()
            case #selector(NSResponder.cancelOperation(_:)): current.cancel()
            case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:)): break
            default: return false
            }
            return true
        }
    }
}

/// Provides a dedicated field editor for each search without taking over other text fields or system preferences.
/// https://developer.apple.com/documentation/appkit/nscell/fieldeditor(for:)
final class SearchCell: NSTextFieldCell {
    /// Reuses the editor as focus leaves and returns within a search. The next search gets a fresh input client.
    private(set) var editor: SearchEditor?

    /// Supplies the single-line field editor at the system's request. The app configures only this view's properties.
    override func fieldEditor(for controlView: NSView) -> NSTextView? {
        if let editor { return editor }
        let view = SearchEditor(frame: .zero)
        view.isFieldEditor = true
        view.isRichText = false
        view.isAutomaticSpellingCorrectionEnabled = false
        editor = view
        return view
    }

    /// Ends the old session and releases references once AppKit stops writing back the query.
    func endSearch() {
        editor?.endSearch()
        editor = nil
    }
}

// Suspends automatic text checking during search input. Restore the editor's options when editing ends because focus
// can return to the same editor within a search.
import AppKit

/// Suspends automatic text checking only in the search field so submitting paths and configuration keys doesn't block
/// on data detection. https://developer.apple.com/documentation/appkit/nscontrol/textdidendeditingnotification
@MainActor
final class SearchTextChecks {
    /// `SearchCell` retains the editor. This weak reference lets it go when the search ends.
    private weak var editor: NSTextView?
    /// Records the user's original options without changing app or system preferences.
    private var original: NSTextCheckingTypes = 0

    /// Accepts only the field editor the current search field actually uses. Duplicate start notifications can't
    /// overwrite the original options.
    func begin(_ input: NSTextView) {
        guard input.isFieldEditor, editor !== input else { return }
        restore()
        editor = input
        original = input.enabledTextCheckingTypes
        input.enabledTextCheckingTypes = 0
    }

    /// Relinquishes focus before fading out so removing the view doesn't synchronously check pending search text with
    /// restored system options. Normal completion sends an end-editing notification. If focus is gone or the control
    /// has been removed, restores the settings directly.
    func finish() {
        guard let editor else { return }
        if let window = editor.window, window.firstResponder === editor {
            window.makeFirstResponder(nil)
        }
        restore(editor)
    }

    /// Preserves this field's options when another window ends editing. Restores them even if the overlay is removed
    /// directly.
    func restore(_ input: NSTextView? = nil) {
        guard let editor, input == nil || input === editor else { return }
        if editor.enabledTextCheckingTypes == 0 { editor.enabledTextCheckingTypes = original }
        self.editor = nil
    }
}

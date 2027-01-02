// The search field keeps a native text view for one query. Closing search retires its input method client before the
// next query.
import AppKit

/// SearchCell supplies this editor to AppKit. Selection, input candidates, and layout share NSTextView's own input
/// context. https://developer.apple.com/documentation/appkit/nsresponder/inputcontext
final class SearchEditor: NSTextView {
    /// Ignores late commits, candidate selections, and deletion commands from the input method after editing ends.
    private var ended = false

    /// Ends editing before clearing the composition and text. The old input client rejects further actions even if the
    /// system briefly retains it.
    func endSearch() {
        guard !ended else { return }
        // Let the native editor finish the text operations needed to unmark text before blocking external input.
        // Disabling insertText too early leaves the input method's composition state in place until the next layout.
        if hasMarkedText() { unmarkText() }
        ended = true
        inputContext?.discardMarkedText()
        if let window, window.firstResponder === self { window.makeFirstResponder(nil) }
        string = ""
    }

    /// Commits a candidate or replaces the selection only during this session.
    override func insertText(_ input: Any, replacementRange: NSRange) {
        guard !ended else { return }
        super.insertText(input, replacementRange: replacementRange)
    }

    /// Prevents late candidates from restarting composition after the session ends.
    override func setMarkedText(_ input: Any, selectedRange: NSRange, replacementRange: NSRange) {
        guard !ended else { return }
        super.setMarkedText(input, selectedRange: selectedRange, replacementRange: replacementRange)
    }

    /// Blocks the old client's Delete and Return commands before they reach a new search through the responder chain.
    override func doCommand(by selector: Selector) {
        guard !ended else { return }
        super.doCommand(by: selector)
    }
}

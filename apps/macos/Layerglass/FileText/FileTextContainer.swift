// The text container for `FileTextNSView`. The first fragment of a line with an end-of-line note reserves space on the
// right for the note. Other lines use the full width.

import AppKit

/// Lays out text like the system container with one exception. On lines with an end-of-line note, the first fragment
/// reserves space on the right for the note and wraps there. Subsequent fragments and lines without notes use the full
/// width. The layout manager asks this container how much room each fragment can use.
final class FileTextContainer: NSTextContainer {
    /// Maps each affected line's UTF-16 start offset in the displayed section to the width reserved on the right of its
    /// first fragment.
    var reserved: [Int: CGFloat] = [:]

    /// Lines of different widths make the container nonrectangular. This tells the layout manager to ask about each
    /// fragment.
    override var isSimpleRectangularTextContainer: Bool {
        reserved.isEmpty
    }

    /// Divides the width of TextKit's proposed line fragment between file text and the trailing note and returns the
    /// area available for text layout.
    override func lineFragmentRect(
        forProposedRect proposedRect: NSRect, at characterIndex: Int, writingDirection baseWritingDirection: NSWritingDirection,
        remaining remainingRect: UnsafeMutablePointer<NSRect>?
    ) -> NSRect {
        var rect = super.lineFragmentRect(
            forProposedRect: proposedRect, at: characterIndex, writingDirection: baseWritingDirection,
            remaining: remainingRect)
        // If this fragment starts a line with a note, reserve the note's width on the right but leave at least half the
        // width for text.
        if let room = reserved[characterIndex] {
            rect.size.width = max(rect.width - room, rect.width / 2)
        }
        return rect
    }
}

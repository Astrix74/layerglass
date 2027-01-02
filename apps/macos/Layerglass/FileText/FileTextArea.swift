// Displays file text in a read-only system `NSTextView`. Users need to select and copy the entire file (⌘A, ⌘C), and
// separate SwiftUI `Text` views don't support selection across lines. `FileTextContent` prepares the text and styling.
// The view draws line numbers, backgrounds for highlighted lines, and end-of-line notes separately so selection and
// copying include only the original text. The view is as tall as the full text and scrolls with its enclosing scroll
// view.
//
// Security rules (see "Interface" in docs/security-model.md) apply here. All links in the text use
// `layerglass-mark:<index>`. The view handles every click so the system never opens anything. Automatic link and data
// detection, spell checking, undo, and Writing Tools are all off. Revealed secrets live only in this text, which is
// rebuilt in full when the content changes.

import AppKit
import SwiftUI

/// The file text area for SwiftUI.
struct FileTextArea: NSViewRepresentable {
    /// The content that determines whether the native view needs to lay out the text again. Compares marks and items
    /// the user can open by value.
    struct ContentKey: Equatable {
        /// The file ID and version of the text on disk.
        let version: String
        /// The file's role determines which catalog supplies end-of-line notes.
        let role: FileRole?
        /// The current tool, whose terminology supplies the kind names at the ends of lines.
        let tool: ToolId?
        /// The first line to display.
        let from: UInt32
        /// The lines to highlight.
        let highlight: ClosedRange<UInt32>?
        /// Imports, links, secrets, and end-of-line notes in the text.
        let marks: [Mark]
        /// IDs of items the user can open from the text on this page.
        let destinations: Set<String>
        /// IDs of secrets the user has revealed, scoped to the file and version.
        let revealed: Set<String>
        /// End-of-line diagnostics for the current file version.
        var diagnostics: [UInt32: [LineLabel]] = [:]
        /// The section currently passed to TextKit. The first section of the file has index zero.
        var section = 0

        /// Reuses the same file marks when switching sections.
        func onSection(_ index: Int) -> Self {
            var value = self
            value.section = index
            return value
        }

        /// Whether this content can stand in while `requested` is being prepared. It must cover the same part of the
        /// same file version and reveal no values that `requested` keeps masked.
        func canStand(for requested: Self) -> Bool {
            version == requested.version && from == requested.from && revealed.isSubset(of: requested.revealed)
        }

        /// Whether mark indices refer to the same things. If only the set of revealed values differs, a click still
        /// targets the same mark.
        func hasSameMarks(as other: Self) -> Bool {
            version == other.version && marks == other.marks
        }

        /// Whether the current text selection can survive an annotation update. Revealing original values or changing
        /// the displayed range shifts character positions.
        func hasSameText(as other: Self) -> Bool {
            version == other.version && from == other.from && revealed == other.revealed && section == other.section
        }
    }

    /// Identifies the current text and its annotations.
    let key: ContentKey
    /// Prepares the content to draw. Runs only when the fingerprint changes because each pass reads the entire text.
    let content: () -> FileTextContent
    /// Supplies the entire original text for Select All followed by Copy when reading in sections, subject to current
    /// visibility permissions.
    var fullText: NSAttributedString? = nil
    /// Reports the index of a mark clicked in the text.
    let onMark: (Int) -> Void
    /// Reports the corresponding item ID when the user clicks an end-of-line note.
    let onItem: (String) -> Void
    /// Reports the bounds of the highlighted lines within this view after layout, or `nil` if there are none.
    let onMarked: (CGRect?) -> Void

    /// Creates a delegate that handles clicks on marks in the original text. SwiftUI replaces its callbacks when the
    /// text view updates.
    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    /// Creates a read-only, selectable TextKit view for the current file text and connects line numbers, end-of-line
    /// notes, and source links.
    func makeNSView(context: Context) -> FileTextNSView {
        // Use the older layout engine (TextKit 1) because it exposes the position of each line for drawing line numbers
        // and end-of-line notes.
        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        manager.backgroundLayoutEnabled = false
        let container = FileTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        let view = FileTextNSView(frame: .zero, textContainer: container)
        view.isEditable = false
        view.isSelectable = true
        view.isRichText = false
        view.drawsBackground = false
        view.allowsUndo = false
        // SwiftUI supplies both dimensions. The view doesn't grow on its own.
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        view.textContainerInset = .zero
        // Treat file contents as plain text. Disable address, phone number, and date detection, spell checking, and
        // Writing Tools.
        view.isAutomaticLinkDetectionEnabled = false
        view.isAutomaticDataDetectionEnabled = false
        view.isContinuousSpellCheckingEnabled = false
        view.isGrammarCheckingEnabled = false
        view.writingToolsBehavior = .none
        // `FileTextContent` styles links. All we need here is the pointing hand cursor.
        view.linkTextAttributes = [.cursor: NSCursor.pointingHand]
        view.delegate = context.coordinator
        return view
    }

    /// Updates callbacks between SwiftUI and the native view. Resets the current section's attributed text only when
    /// the display key changes.
    func updateNSView(_ view: FileTextNSView, context: Context) {
        context.coordinator.onMark = onMark
        view.onItem = onItem
        view.onMarked = onMarked
        view.fullText = fullText
        guard view.shownKey != key else { return }
        view.show(content(), key: key)
    }

    /// Asks the text view to measure itself at the valid width supplied by SwiftUI. Defers to system layout until the
    /// width is known.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: FileTextNSView, context: Context) -> CGSize? {
        // Wrap at the proposed width and derive the height from the layout. Without a width, let SwiftUI choose another
        // sizing method.
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: nsView.height(forWidth: width))
    }

    /// Handles clicks on links in the text.
    @MainActor final class Coordinator: NSObject, NSTextViewDelegate {
        /// The action to take when the user clicks a mark.
        var onMark: (Int) -> Void = { _ in }

        /// Routes internal mark links in the original text back to the detail column and overrides the system's default
        /// link handling.
        func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
            // `FileTextContent` inserts links in the form `layerglass-mark:<index>`. Always report the click as
            // handled, whatever the target, so the system won't try to open it.
            if let index = (link as? String).flatMap(FileTextContent.markIndex) { onMark(index) }
            return true
        }
    }
}

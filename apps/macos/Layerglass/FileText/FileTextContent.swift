// Prepares the file for the text view (`FileTextArea`), including a single attributed string, line starts, end-of-line
// notes, and lines to highlight. Clickable marks for masked secrets, imports, and links use `layerglass-mark:<index>`,
// where the index is the position in `FileView.marks`. Links never contain addresses from the file, so the system can't
// open them on click (see "Interface" in docs/security-model.md). Line numbers and notes stay outside the string so
// Select All and Copy yield the original file text.

import AppKit

/// Everything the text view draws.
struct FileTextContent: @unchecked Sendable {
    /// The full attributed text with newline characters between lines.
    let text: NSAttributedString
    /// The UTF-16 offset of each line's start in `text`, in display order.
    let lineStarts: [Int]
    /// The file line number of the first visible line. It can differ from 1 when showing only the Markdown body.
    let firstLine: UInt32
    /// End-of-line notes by line number in the file.
    let labels: [UInt32: LineNotes]
    /// The range of file line numbers to highlight, or `nil` for no highlight.
    let marked: ClosedRange<UInt32>?

    /// The link prefix for a mark, followed by its index.
    private static let markLink = "layerglass-mark:"

    /// Returns the link for the mark at `index`.
    static func link(toMark index: Int) -> String { markLink + String(index) }

    /// Returns the mark index for `link`, or `nil` for links that didn't originate here.
    static func markIndex(of link: String) -> Int? {
        link.hasPrefix(markLink) ? Int(link.dropFirst(markLink.count)) : nil
    }

    /// A monospaced font at the system callout size.
    static var font: NSFont {
        .monospacedSystemFont(ofSize: NSFont.preferredFont(forTextStyle: .callout).pointSize, weight: .regular)
    }

    /// Gets the system font and paragraph styles on the main thread. Once published, the read-only attribute tables can
    /// be used by independent text storage on background threads.
    final class Palette: @unchecked Sendable {
        /// The font, foreground color, and paragraph spacing for the entire section.
        let base: [NSAttributedString.Key: Any]
        /// Text attributes by token kind. Background construction of the attributed string applies them to each token's
        /// range.
        let token: [TokenKind: [NSAttributedString.Key: Any]]

        /// Reads system fonts, colors, and paragraph settings on the main thread to build a style table for reuse
        /// during background layout.
        @MainActor init() {
            let regular = FileTextContent.font
            let bold = NSFont.monospacedSystemFont(ofSize: regular.pointSize, weight: .semibold)
            let italic = NSFontManager.shared.convert(regular, toHaveTrait: .italicFontMask)
            let paragraph = NSMutableParagraphStyle()
            paragraph.lineSpacing = 2 * Layout.fileLinePadding
            base = [.font: regular, .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraph.copy()]
            var styles: [TokenKind: [NSAttributedString.Key: Any]] = [:]
            for kind: TokenKind in [.key, .string, .number, .keyword, .comment, .link, .heading, .strong, .emphasis] {
                var style: [NSAttributedString.Key: Any] = [:]
                if let color = kind.color { style[.foregroundColor] = color }
                if kind.isBold { style[.font] = bold }
                if kind.isItalic { style[.font] = italic }
                styles[kind] = style
            }
            token = styles
        }
    }

    /// Prepares the content to draw. The file read by the core is in `view`, and `lines` holds the same file split into
    /// lines. The file's `role` identifies its purpose for the tool. For example, keyboard shortcut files and settings
    /// files have different end-of-line notes. The current tool is `tool`, the first line to show is `from`, and
    /// `highlight` specifies the lines to highlight. If `onPage` says an item isn't on the current page, its note isn't
    /// clickable. Given a secret's index, `revealed` returns its original value if revealed or `nil` otherwise.
    static func make(
        view: FileView, lines: FileLines, role: FileRole?, tool: ToolId?, from: UInt32, highlight: ClosedRange<UInt32>?,
        palette: Palette, diagnostics: [UInt32: [LineLabel]] = [:],
        onPage: (String) -> Bool = { _ in true }, revealed: (UInt32) -> String?
    ) -> FileTextContent {
        var plain = ""
        plain.reserveCapacity(view.text.utf8.count)
        var runs: [(NSRange, TokenKind?, Int?)] = []
        var offset = 0
        var starts: [Int] = []
        var labels: [UInt32: LineNotes] = [:]
        // Draw one blank line numbered `from` even for a file with no lines.
        let last = max(UInt32(lines.lines.count), from)
        for number in from...last {
            if Task.isCancelled { break }
            if number > from {
                plain.append("\n")
                offset += 1
            }
            starts.append(offset)
            let segments = lines.segments(of: number)
            // Show original values for revealed secrets and leave everything else as is.
            let shown = FileLines.shownTexts(segments) { index in
                let mark = view.marks[index]
                guard mark.kind == .secret, let secret = mark.secret else { return nil }
                return revealed(secret)
            }
            for (segment, string) in zip(segments, shown) {
                plain.append(string)
                let length = string.utf16.count
                if length > 0 && (segment.token != nil || segment.mark != nil) {
                    runs.append((NSRange(location: offset, length: length), segment.token, segment.mark))
                }
                offset += length
            }
            let notes = lines.trailing[number, default: []].compactMap { _, mark -> LineLabel? in
                guard let text = mark.lineLabel(role: role, tool: tool) else { return nil }
                return LineLabel(name: mark.key, text: text, item: mark.item.flatMap { onPage($0) ? $0 : nil })
            }
            let entries = diagnostics[number, default: []] + notes
            if !entries.isEmpty { labels[number] = LineNotes(entries: entries) }
        }
        let text = NSMutableAttributedString(string: plain, attributes: palette.base)
        text.beginEditing()
        for (range, kind, index) in runs {
            if Task.isCancelled { break }
            var style = kind.flatMap { palette.token[$0] } ?? [:]
            if let index { addMark(index, marks: view.marks, onPage: onPage, to: &style) }
            if !style.isEmpty { text.addAttributes(style, range: range) }
        }
        text.endEditing()
        // This instance won't change again. TextKit copies it into an NSTextStorage used only on the main thread.
        return FileTextContent(
            text: NSAttributedString(attributedString: text), lineStarts: starts, firstLine: from,
            labels: labels, marked: highlight)
    }

    /// Adds clickable marks and warnings to this text range.
    private static func addMark(
        _ index: Int, marks: [Mark], onPage: (String) -> Bool, to style: inout [NSAttributedString.Key: Any]
    ) {
        let mark = marks[index]
        switch mark.kind {
        case .secret:
            // Clicking a masked value reveals it and clicking again masks it. Add a background tint to show it's
            // clickable.
            style[.link] = link(toMark: index)
            style[.backgroundColor] = NSColor.secondaryLabelColor.withAlphaComponent(Layout.tagTint)
        case .import, .link:
            // Imports and links open in the detail column when clicked. An existing file that wasn't read this time has
            // no target to open, so show it as plain text.
            guard mark.file != nil || mark.item.map(onPage) == true else { break }
            style[.link] = link(toMark: index)
            style[.foregroundColor] = NSColor.linkColor
        case .folder:
            style[.underlineStyle] = NSUnderlineStyle.single.union(.patternDot).rawValue
        case .missing:
            // Add a dashed underline as well as red text so the warning doesn't rely on color alone.
            style[.foregroundColor] = NSColor.systemRed
            style[.underlineStyle] = NSUnderlineStyle.single.union(.patternDash).rawValue
            style[.underlineColor] = NSColor.systemRed
        case .error:
            style[.backgroundColor] = NSColor.systemRed.withAlphaComponent(Layout.highlightTint)
            style[.underlineStyle] = NSUnderlineStyle.single.rawValue
            style[.underlineColor] = NSColor.systemRed
        case .key, .defines:
            break
        }
    }
}

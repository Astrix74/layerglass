// The text view in `FileTextArea` adds three elements to the system `NSTextView` without changing the file contents. It
// draws line numbers on the left, a full-width background on highlighted lines, and notes on the right. Each note shows
// the key's catalog description or the kind of item defined on the line. The text leaves room for the note. Clicking it
// opens the corresponding item if there is one. The view draws only visible lines.

import AppKit

/// A read-only text view with line numbers, highlighted lines, and end-of-line notes.
final class FileTextNSView: NSTextView {
    /// The displayed content's fingerprint. `FileTextArea` uses it to decide whether to rebuild.
    private(set) var shownKey: FileTextArea.ContentKey?
    /// Handles clicks on end-of-line notes by passing the item ID.
    var onItem: (String) -> Void = { _ in }
    /// Notifies the caller when the bounds of the highlighted lines change.
    var onMarked: (CGRect?) -> Void = { _ in }
    /// The full text shown in sections. Only values explicitly revealed this time appear unmasked.
    var fullText: NSAttributedString?
    private var selectedWholeFile = false
    /// The current keyboard stop (`FileTextFocus.swift`), or `nil` if there isn't one. Remembers the stop after focus
    /// leaves, but the system draws the focus ring only while this view has focus.
    var focusedStop: KeyStop? {
        didSet { if focusedStop != oldValue { noteFocusRingMaskChanged() } }
    }
    /// Whether Keyboard Navigation is enabled in system settings.
    var navigatesByKeyboard: () -> Bool = { NSApp.isFullKeyboardAccessEnabled }

    /// The UTF-16 offset of each line's start in the displayed section.
    private var lineStarts: [Int] = []
    /// The file line number of the first displayed line.
    private var firstLine = 1
    /// End-of-line notes by line number in the file.
    private(set) var labels: [Int: LineNotes] = [:]
    /// The file line numbers to highlight.
    private var marked: ClosedRange<Int>?
    /// The width of the line number gutter, including the gap before the text.
    private var gutter: CGFloat = 0
    /// The last reported bounds of the highlighted lines. Unchanged bounds don't need another report.
    private var reported: CGRect?
    /// The tooltip attached to the end-of-line note column. It must be removed before resizing.
    private var labelToolTip: NSView.ToolTipTag?
    /// The layout height cached for a given width and the reading position before a width change.
    private let fileLayout = FileTextLayout()
    /// End-of-line notes already exposed to VoiceOver, keyed by file line number. The system asks for names and
    /// positions later and doesn't retain the elements, so the view keeps them here.
    private var noteElements: [Int: [NoteElement]] = [:]

    /// Displays `content` with `key` as its fingerprint.
    func show(_ content: FileTextContent, key: FileTextArea.ContentKey) {
        let selection = shownKey?.hasSameText(as: key) == true ? selectedRanges : nil
        if selection == nil { selectedWholeFile = false }
        // The same line and column can refer to something else in another version.
        if shownKey?.version != key.version { focusedStop = nil }
        fileLayout.forget()
        shownKey = key
        lineStarts = content.lineStarts
        firstLine = Int(content.firstLine)
        labels = Dictionary(uniqueKeysWithValues: content.labels.map { (Int($0.key), $0.value) })
        noteElements = [:]
        marked = content.marked.map { Int($0.lowerBound)...Int($0.upperBound) }
        // Size the gutter to fit the number of digits in the largest line number.
        let digits = String(firstLine + max(lineStarts.count, 1) - 1).count
        gutter = CGFloat(digits) * Layout.digitWidth + Layout.rowSpacing
        // On lines with a note, leave room on the right of the first fragment for the note and a small gap.
        var reserved: [Int: CGFloat] = [:]
        var widths: [String: CGFloat] = [:]
        for (line, label) in labels where lineStarts.indices.contains(line - firstLine) {
            let title = label.text
            let width = widths[title] ?? labelWidth(title)
            widths[title] = width
            reserved[lineStarts[line - firstLine]] = width + Layout.rowSpacing
        }
        if let container = textContainer as? FileTextContainer {
            container.reserved = reserved
            // Different lines now reserve space. Tell the layout manager the container's shape has changed.
            layoutManager?.textContainerChangedGeometry(container)
        }
        // Supply a readable width before adding text. The view may still have zero size when it first enters the
        // window.
        let initialWidth = bounds.width > gutter + 1 ? bounds.width : Layout.panelIdealWidth
        fitContainer(to: initialWidth)
        textStorage?.setAttributedString(content.text)
        if let selection { selectedRanges = selection }
        invalidateIntrinsicContentSize()
        placeToolTip()
        reportMarked()
        // The current stop might no longer open or might fall outside this section.
        if let stop = focusedStop {
            if keyPlaces().contains(where: { $0.stop == stop }) { noteFocusRingMaskChanged() } else { focusedStop = nil }
        }
    }

    /// Starts the text to the right of the line number gutter.
    override var textContainerOrigin: NSPoint {
        NSPoint(x: gutter, y: 0)
    }

    /// Returns the full text height after wrapping and laying out the text at an overall width of `width`.
    func height(forWidth width: CGFloat) -> CGFloat {
        fileLayout.height(width: max(width - gutter, 1), in: self)
    }

    /// Receives the new size from window layout and keeps the text container width and line fragment positions in sync.
    override func setFrameSize(_ newSize: NSSize) {
        let widthChanged = bounds.width != newSize.width
        super.setFrameSize(newSize)
        fitContainer(to: newSize.width)
        // SwiftUI caches measurements for embedded AppKit views. When the actual width changes, have it measure the
        // full text height again. Otherwise, restoring a maximized column can reuse the wider column's height and clip
        // text that wraps in the narrower column. See
        // https://developer.apple.com/documentation/appkit/nsview/invalidateintrinsiccontentsize().
        if widthChanged { invalidateIntrinsicContentSize() }
        placeToolTip()
        reportMarked()
        fileLayout.restore(in: self)
    }

    /// Matches the wrapping width to the view's actual width before drawing. SwiftUI tries other widths when measuring
    /// height (`height(forWidth:)`) and may leave the view's size unchanged afterward, leaving text wrapped at a trial
    /// width.
    override func viewWillDraw() {
        super.viewWillDraw()
        fitContainer(to: bounds.width)
        fileLayout.restore(in: self)
    }

    /// Registers a tooltip over the strip along the right edge where notes appear. Registers it again when the content
    /// or view size changes.
    private func placeToolTip() {
        if let labelToolTip { removeToolTip(labelToolTip) }
        labelToolTip = nil
        guard !labels.isEmpty else { return }
        let strip = NSRect(
            x: bounds.width - Layout.lineLabelWidth, y: 0, width: Layout.lineLabelWidth, height: bounds.height)
        labelToolTip = addToolTip(strip, owner: self, userData: nil)
    }

    /// Sets the text width to the overall `width` minus the line number gutter. For lines with notes,
    /// `FileTextContainer` reserves additional space.
    private func fitContainer(to width: CGFloat) {
        fileLayout.fit(width: max(width - gutter, 1), in: self)
    }

    // MARK: Line positions

    /// Returns the first or last fragment of the displayed line at `index` in view coordinates, counting from 0. The
    /// fragments differ when a line wraps. Returns `nil` if the line doesn't exist.
    private func fragment(ofLine index: Int, last: Bool = false) -> NSRect? {
        guard let layoutManager, let textStorage, lineStarts.indices.contains(index) else { return nil }
        let start = lineStarts[index]
        let end = index + 1 < lineStarts.count ? lineStarts[index + 1] - 1 : textStorage.length
        let character = last && end > start ? end - 1 : start
        guard character < textStorage.length else { return layoutManager.extraLineFragmentRect.offsetBy(dx: gutter, dy: 0) }
        let glyph = layoutManager.glyphIndexForCharacter(at: character)
        return layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).offsetBy(dx: gutter, dy: 0)
    }

    /// Returns the displayed line at height `y`, or the nearest line if the point falls outside the text.
    private func line(atY y: CGFloat) -> Int? {
        guard let layoutManager, let textContainer, !lineStarts.isEmpty else { return nil }
        // A trailing blank line has no character to find by height. A point inside its fragment belongs to the last
        // line.
        let extra = layoutManager.extraLineFragmentRect
        if !extra.isEmpty, y >= extra.minY {
            return lineStarts.count - 1
        }
        let glyph = layoutManager.glyphIndex(for: NSPoint(x: 0, y: y), in: textContainer)
        return line(holding: layoutManager.characterIndexForGlyph(at: glyph))
    }

    /// Finds the displayed line containing offset `character` by taking the last line that starts at or before that
    /// offset.
    private func line(holding character: Int) -> Int {
        var low = 0
        var high = lineStarts.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if lineStarts[middle] <= character { low = middle } else { high = middle - 1 }
        }
        return low
    }

    /// The full-width bounds of all highlighted lines, or `nil` if there's no highlight or layout hasn't run yet.
    private var markedRect: NSRect? {
        guard let marked else { return nil }
        if let storage = textStorage, storage.length >= Layout.fileLayoutThreshold,
            let manager = layoutManager
        {
            let upper = marked.upperBound - firstLine
            guard lineStarts.indices.contains(upper) else { return nil }
            let end = upper + 1 < lineStarts.count ? lineStarts[upper + 1] : storage.length
            guard manager.firstUnlaidCharacterIndex() >= end else { return nil }
        }
        guard let top = fragment(ofLine: marked.lowerBound - firstLine),
            let bottom = fragment(ofLine: marked.upperBound - firstLine, last: true)
        else { return nil }
        return NSRect(x: 0, y: top.minY, width: bounds.width, height: bottom.maxY - top.minY)
    }

    /// Reports changes to the bounds of highlighted lines after the current drawing pass. Layout is often still in
    /// progress here, and changing external state would trigger another pass.
    func reportMarked() {
        let rect = bounds.width > 0 ? markedRect : nil
        guard rect != reported else { return }
        reported = rect
        DispatchQueue.main.async { [weak self] in
            self?.onMarked(rect)
        }
    }

    // MARK: Drawing

    /// Draws visible text and annotations according to the current text layout.
    override func draw(_ dirtyRect: NSRect) {
        drawAround(dirtyRect)
        super.draw(dirtyRect)
    }

    /// Draws highlight backgrounds, line numbers, and end-of-line notes only for visible lines in `dirty`.
    private func drawAround(_ dirty: NSRect) {
        guard !lineStarts.isEmpty else { return }
        if let band = markedRect, band.intersects(dirty) {
            NSColor.systemYellow.withAlphaComponent(Layout.highlightTint).setFill()
            band.fill()
        }
        guard let top = line(atY: dirty.minY), let bottom = line(atY: dirty.maxY), top <= bottom else { return }
        let numberStyle: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: FileTextContent.font.pointSize, weight: .regular),
            .foregroundColor: NSColor.tertiaryLabelColor,
        ]
        for index in top...bottom {
            guard let first = fragment(ofLine: index) else { continue }
            let number = NSAttributedString(string: String(firstLine + index), attributes: numberStyle)
            // Right-align line numbers against the gap before the text.
            number.draw(at: NSPoint(x: gutter - Layout.rowSpacing - number.size().width, y: first.minY))
            if let label = labels[firstLine + index] {
                draw(label, in: labelRect(beside: first, text: label.text))
            }
        }
    }

    /// Text styling for end-of-line notes.
    private var labelStyle: [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        // Truncate notes that don't fit on one line. The tooltip shows the full text.
        paragraph.lineBreakMode = .byTruncatingTail
        return [
            .font: NSFont.preferredFont(forTextStyle: .caption1),
            .foregroundColor: NSColor.secondaryLabelColor,
            .paragraphStyle: paragraph,
        ]
    }

    /// Returns the width of the note text plus padding on both sides, capped at `lineLabelWidth`. Longer notes are
    /// truncated.
    private func labelWidth(_ text: String) -> CGFloat {
        let size = NSAttributedString(string: text, attributes: labelStyle).size()
        return min(ceil(size.width) + 2 * Layout.tagPadding, Layout.lineLabelWidth)
    }

    /// Places a note at the view's right edge, vertically centered beside the line's first fragment. Even in a narrow
    /// view, `FileTextContainer` reserves at least half the width for text. The note gets at most the other half and
    /// truncates before it overlaps the text.
    private func labelRect(beside fragment: NSRect, text: String) -> NSRect {
        let height = ceil(NSAttributedString(string: text, attributes: labelStyle).size().height)
        let room = max((bounds.width - gutter) / 2 - Layout.rowSpacing, 0)
        let width = min(labelWidth(text), room)
        return NSRect(x: bounds.maxX - width, y: fragment.midY - height / 2, width: width, height: height)
    }

    /// Draws a note in small gray type on a rounded light gray background to match the labels in the list.
    private func draw(_ label: LineNotes, in rect: NSRect) {
        NSColor.quaternaryLabelColor.setFill()
        NSBezierPath(roundedRect: rect, xRadius: rect.height / 2, yRadius: rect.height / 2).fill()
        var style = labelStyle
        if label.warns { style[.foregroundColor] = NSColor.systemOrange }
        let text = NSAttributedString(string: label.text, attributes: style)
        text.draw(with: rect.insetBy(dx: Layout.tagPadding, dy: 0), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
    }

    // MARK: Clicks and hover

    /// Returns the note and its bounds on the line at `point.y`, or `nil` if the line has no note or the click missed
    /// it.
    func label(at point: NSPoint) -> LineNotes? {
        guard !labels.isEmpty, let index = line(atY: point.y), let label = labels[firstLine + index],
            let first = fragment(ofLine: index),
            labelRect(beside: first, text: label.text).contains(point)
        else { return nil }
        return label
    }

    /// Handles navigation through end-of-line notes first and passes ordinary clicks to system text selection.
    /// Selecting with the mouse ends whole-document copy mode.
    override func mouseDown(with event: NSEvent) {
        selectedWholeFile = false
        focusedStop = nil
        let point = convert(event.locationInWindow, from: nil)
        if let notes = label(at: point), open(notes, at: point) { return }
        super.mouseDown(with: event)
    }

    /// Opens the notes for a line. Shows a menu for several notes or opens the item directly for a single note. Returns
    /// `false` if there's nothing to open.
    @discardableResult
    func open(_ notes: LineNotes, at point: NSPoint) -> Bool {
        if notes.entries.count > 1 {
            menu(for: notes).popUp(positioning: nil, at: point, in: self)
            return true
        }
        guard let item = notes.entries.first?.item else { return false }
        onItem(item)
        return true
    }

    // MARK: Keyboard

    /// Handles navigation between targets in the text first and leaves other keystrokes to the system.
    override func keyDown(with event: NSEvent) {
        if !moveFocus(with: event) { super.keyDown(with: event) }
    }

    /// Focuses a target the user can open when entering the text via the keyboard.
    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted, let window { enterByKeyboard(window.keyViewSelectionDirection) }
        return accepted
    }

    /// Restricts the focus ring to the current stop.
    override var focusRingMaskBounds: NSRect {
        focusedRects.reduce(nil) { $0?.union($1) ?? $1 } ?? .zero
    }

    /// Draws the shape the system uses for the focus ring.
    override func drawFocusRingMask() {
        for rect in focusedRects {
            NSBezierPath(roundedRect: rect, xRadius: Layout.tagPadding / 2, yRadius: Layout.tagPadding / 2).fill()
        }
    }

    /// Select All still selects the whole document. AppKit handles ordinary drag selection within the current section.
    override func selectAll(_ sender: Any?) {
        super.selectAll(sender)
        selectedWholeFile = fullText != nil
    }

    /// Once a keystroke collapses or changes the selection, manually selecting the entire current page copies only that
    /// page.
    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        if ranges.count != 1 || ranges.first?.rangeValue != NSRange(location: 0, length: textStorage?.length ?? 0) {
            selectedWholeFile = false
        }
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
    }

    /// Writes the original text of all sections selected with Select All to the specified pasteboard. The system Copy
    /// command and isolated tests share this operation.
    func copyWholeSelection(to pasteboard: NSPasteboard) -> Bool {
        guard selectedWholeFile, let fullText, selectedRange() == NSRange(location: 0, length: textStorage?.length ?? 0)
        else { return false }
        pasteboard.clearContents()
        return pasteboard.setString(fullText.string, forType: .string)
    }

    /// Copies the whole file across sections without page numbers, line numbers, or diagnostics.
    override func copy(_ sender: Any?) {
        if !copyWholeSelection(to: .general) { super.copy(sender) }
    }

    /// Ignores Force Click for Look Up and previews. The system could recognize and open addresses in the text for a
    /// preview, but addresses from files must stay closed (see "Interface" in docs/security-model.md).
    override func quickLook(with event: NSEvent) {}

    /// Keeps only "Copy" and "Select All" in the context menu. The system menu includes web search, Services, and
    /// Speech, which pass selected text, possibly a newly revealed secret, to other programs.
    override func menu(for event: NSEvent) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: String(localized: "Copy"), action: #selector(copy(_:)), keyEquivalent: "")
        menu.addItem(withTitle: String(localized: "Select All"), action: #selector(selectAll(_:)), keyEquivalent: "")
        return menu
    }

    /// Declines every request from the system to supply selected text to the Services menu. Services would send the
    /// selection, which could contain a newly revealed secret, to another program. Users can still copy or drag text
    /// out themselves.
    override func validRequestor(
        forSendType sendType: NSPasteboard.PasteboardType?, returnType: NSPasteboard.PasteboardType?
    ) -> Any? {
        nil
    }

    // MARK: VoiceOver

    /// VoiceOver can't see the drawn notes, so each gets its own element. A note with a corresponding item is a button
    /// that opens it. Other notes are plain text. Like a native list, the view reports only visible rows. The system
    /// asks again after scrolling.
    override func accessibilityChildren() -> [Any]? {
        let own = super.accessibilityChildren() ?? []
        guard !labels.isEmpty, !visibleRect.isEmpty,
            let top = line(atY: visibleRect.minY), let bottom = line(atY: visibleRect.maxY), top <= bottom
        else { return own }
        return own + ((firstLine + top)...(firstLine + bottom)).flatMap(noteElements(onLine:))
    }

    /// Creates VoiceOver elements for a line's notes on first request. Reuses the same elements so the VoiceOver cursor
    /// can stay on them.
    private func noteElements(onLine line: Int) -> [NoteElement] {
        if let known = noteElements[line] { return known }
        guard let group = labels[line] else { return [] }
        let elements: [NoteElement]
        if group.entries.count > Layout.fileNotesPerMenu {
            let element = NoteElement(role: .menuButton, label: group.text, in: self)
            element.press = { [weak self] in
                guard let self, let rect = noteRect(onLine: line) else { return }
                menu(for: group).popUp(positioning: nil, at: rect.origin, in: self)
            }
            elements = [element]
        } else {
            elements = group.entries.map { label in
                let element = NoteElement(
                    role: label.item == nil ? .staticText : .button,
                    label: group.entries.count == 1 ? label.text : label.description, in: self)
                if let item = label.item { element.press = { [weak self] in self?.onItem(item) } }
                return element
            }
        }
        for element in elements {
            element.place = { [weak self] in
                guard let self, let window, let rect = noteRect(onLine: line) else { return .zero }
                return window.convertToScreen(convert(rect, to: nil))
            }
        }
        noteElements[line] = elements
        return elements
    }

    /// Returns the bounds in this view of the note on file line `line`, or `nil` if that line has no note or falls
    /// outside the displayed text.
    func noteRect(onLine line: Int) -> NSRect? {
        guard let group = labels[line], let first = fragment(ofLine: line - firstLine) else { return nil }
        return labelRect(beside: first, text: group.text)
    }

    /// Returns the full note text when the pointer hovers over a note and nothing elsewhere. The system asks about the
    /// column registered with `addToolTip`.
    @objc func view(
        _ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint, userData data: UnsafeMutableRawPointer?
    ) -> String {
        label(at: point)?.entries.map(\.description).joined(separator: "\n") ?? ""
    }
}

/// The VoiceOver element for one end-of-line note. Activating a button invokes `press`.
private final class NoteElement: NSAccessibilityElement {
    /// The action to perform when pressed, or `nil` for plain text.
    var press: (() -> Void)?
    /// The current position on screen. Recalculates it on every request because scrolling and width changes can move
    /// it.
    var place: () -> NSRect = { .zero }

    /// Creates an element belonging to `view`.
    init(role: NSAccessibility.Role, label: String, in view: NSView) {
        super.init()
        setAccessibilityParent(view)
        setAccessibilityRole(role)
        setAccessibilityLabel(label)
    }

    /// Supplies the frame for both the VoiceOver cursor and the press location.
    override func accessibilityFrame() -> NSRect { place() }

    /// Forwards the accessibility press to the current mark. Reports failure when no action is available.
    override func accessibilityPerformPress() -> Bool {
        guard let press else { return false }
        press()
        return true
    }
}

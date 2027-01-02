// Keyboard navigation reaches imports, links, masked values, and end-of-line notes with corresponding items. With
// Keyboard Navigation enabled in system settings, Tab and Shift-Tab move between them in order. Return or Space opens
// the target. Past the last stop, focus moves to the next control. See
// <https://developer.apple.com/documentation/appkit/nsapplication/isfullkeyboardaccessenabled>.

import AppKit

extension FileTextNSView {
    /// A keyboard stop identified by its position and kind in the file. Within a file version, adding or removing other
    /// marks or revealing and masking values leaves its identity unchanged.
    enum KeyStop: Equatable {
        /// An inline mark identified by its starting line, character position, and kind.
        case mark(line: Int, start: UInt32, kind: MarkKind)
        /// End-of-line notes identified by their line number in the file.
        case notes(line: Int)
    }

    /// A keyboard stop and the information needed to open it.
    struct KeyPlace {
        /// Identifies the stop.
        let stop: KeyStop
        /// The inline mark's link and current character range. End-of-line notes lie outside the text, so this is `nil`
        /// for them.
        var text: (link: String, range: NSRange)?
    }

    /// Returns keyboard stops from top to bottom, with inline marks before notes on the same line.
    func keyPlaces() -> [KeyPlace] {
        guard let textStorage, let marks = shownKey?.marks else { return [] }
        var places: [(line: Int, place: KeyPlace)] = []
        textStorage.enumerateAttribute(.link, in: NSRange(location: 0, length: textStorage.length)) { value, range, _ in
            guard let link = value as? String, let index = FileTextContent.markIndex(of: link), marks.indices.contains(index)
            else { return }
            let mark = marks[index]
            let line = Int(mark.line)
            places.append((line, KeyPlace(stop: .mark(line: line, start: mark.start, kind: mark.kind), text: (link, range))))
        }
        for (line, notes) in labels where notes.entries.contains(where: { $0.item != nil }) {
            places.append((line, KeyPlace(stop: .notes(line: line))))
        }
        // Inline marks are already in position order. A stable sort preserves that order.
        return places.enumerated().sorted { a, b in
            let (left, right) = (a.element, b.element)
            if left.line != right.line { return left.line < right.line }
            let (leftNotes, rightNotes) = (left.place.text == nil, right.place.text == nil)
            return leftNotes == rightNotes ? a.offset < b.offset : rightNotes
        }.map(\.element.place)
    }

    /// The current location of the focused stop, or `nil` if it can no longer be opened.
    private var focusedPlace: KeyPlace? {
        focusedStop.flatMap { stop in keyPlaces().first { $0.stop == stop } }
    }

    /// Handles a keystroke. Returning `false` lets the system move focus to the next control or scroll as usual.
    func moveFocus(with event: NSEvent) -> Bool {
        guard navigatesByKeyboard(), event.modifierFlags.isDisjoint(with: [.command, .control, .option]) else { return false }
        switch event.specialKey {
        case .tab: return moveFocus(by: 1)
        case .backTab: return moveFocus(by: -1)
        case .carriageReturn, .enter: return openFocused()
        default: return event.charactersIgnoringModifiers == " " && openFocused()
        }
    }

    /// Focuses the first stop when entering the text with Tab and the last with Shift-Tab. Closing search returns focus
    /// directly to the previous stop.
    func enterByKeyboard(_ direction: NSWindow.SelectionDirection) {
        guard navigatesByKeyboard() else { return }
        let places = keyPlaces()
        switch direction {
        case .selectingNext: _ = focus(places.first)
        case .selectingPrevious: _ = focus(places.last)
        default: break
        }
    }

    /// Moves to the next stop (1) or the previous one (-1). With no current stop, moving down starts at the first stop
    /// and moving up leaves the text.
    private func moveFocus(by step: Int) -> Bool {
        let places = keyPlaces()
        let current = focusedStop.flatMap { stop in places.firstIndex { $0.stop == stop } }
        return focus(places.element(at: current.map { $0 + step } ?? (step > 0 ? 0 : -1)))
    }

    /// Focuses the stop and scrolls it into view. Clears the stop and returns `false` for `nil`.
    private func focus(_ place: KeyPlace?) -> Bool {
        focusedStop = place?.stop
        guard let place else { return false }
        if let area = focusRects(of: place).reduce(nil, { $0?.union($1) ?? $1 }) {
            scrollToVisible(area.insetBy(dx: 0, dy: -Layout.rowSpacing))
        }
        return true
    }

    /// Opens the focused stop just as a mouse click would.
    private func openFocused() -> Bool {
        guard let place = focusedPlace else { return false }
        if let text = place.text {
            clicked(onLink: text.link, at: text.range.location)
        } else if case .notes(let line) = place.stop, let notes = labels[line], let rect = noteRect(onLine: line) {
            open(notes, at: rect.origin)
        }
        return true
    }

    /// The rectangles for the current focus ring, one per line if the mark wraps.
    var focusedRects: [NSRect] {
        focusedPlace.map(focusRects) ?? []
    }

    /// Returns the rectangles a stop occupies in this view.
    private func focusRects(of place: KeyPlace) -> [NSRect] {
        switch place.stop {
        case .notes(let line): return noteRect(onLine: line).map { [$0] } ?? []
        case .mark:
            guard let text = place.text, let layoutManager, let textContainer else { return [] }
            var rects: [NSRect] = []
            let glyphs = layoutManager.glyphRange(forCharacterRange: text.range, actualCharacterRange: nil)
            layoutManager.enumerateEnclosingRects(
                forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: textContainer
            ) { rect, _ in
                rects.append(rect.offsetBy(dx: self.textContainerOrigin.x, dy: self.textContainerOrigin.y))
            }
            return rects
        }
    }
}

extension Array {
    /// Returns the element at `index`, or `nil` if the index is out of bounds.
    fileprivate func element(at index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}

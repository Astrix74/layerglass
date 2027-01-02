// Measures file text and preserves the reading position. `FileTextLayout` caches the height for the current width. When
// the width changes, remember the character at the top of the viewport and restore its position after layout. This uses
// AppKit's NSLayoutManager and NSView.scroll(_:), which moves a point in this view to the top of the nearest
// NSClipView.

import AppKit

/// Layout records for a single file text view. Replacing the content clears them.
@MainActor final class FileTextLayout {
    /// The container width and the latest height, which may be an estimate while layout is in progress.
    private var measured: (width: CGFloat, height: CGFloat)?
    /// Lets older incremental layout tasks stop when the text or actual width changes.
    private var revision = 0
    /// The character being read before the width began to change and the distance from its line fragment to the top of
    /// the viewport.
    private var reading: (character: Int, offset: CGFloat)?
    /// Whether the main queue already has a request to restore the reading position after this layout pass. Prevents
    /// repeated scrolling in one frame.
    private var restoring = false

    /// Invalidates the old height and character position after the content changes.
    func forget() {
        revision += 1
        measured = nil
        reading = nil
    }

    /// Adjusts the text container width and preserves the reading position from before the first change. The supplied
    /// `width` already excludes the line number gutter.
    func fit(width: CGFloat, in view: NSTextView) {
        guard let container = view.textContainer, container.size.width != width else { return }
        if reading == nil, measured != nil { reading = anchor(in: view) }
        revision += 1
        container.size = NSSize(width: width, height: .greatestFiniteMagnitude)
        measured = nil
    }

    /// Measures the full text height at the container width. Reuses the result for repeated requests at the same width
    /// without changing the text or selection.
    func height(width: CGFloat, in view: NSTextView) -> CGFloat {
        fit(width: width, in: view)
        if let measured, measured.width == width { return measured.height }
        guard let manager = view.layoutManager, let container = view.textContainer else { return 0 }
        let length = view.textStorage?.length ?? 0
        if length < Layout.fileLayoutThreshold {
            manager.ensureLayout(for: container)
            let height = ceil(manager.usedRect(for: container).height)
            measured = (width, height)
            return height
        }
        // SwiftUI tries very narrow widths during animations and window initialization. Users never read at those
        // widths.
        guard width > 1 else { return Layout.initialFileViewport }
        let viewport = max(view.enclosingScrollView?.contentSize.height ?? 0, Layout.initialFileViewport)
        manager.ensureLayout(forBoundingRect: NSRect(x: 0, y: 0, width: width, height: viewport), in: container)
        let laid = max(manager.firstUnlaidCharacterIndex(), 1)
        let used = ceil(manager.usedRect(for: container).height)
        let height = laid >= length ? used : max(used, used * CGFloat(length) / CGFloat(laid))
        measured = (width, height)
        if laid < length { continueLayout(in: view, width: width, revision: revision) }
        return height
    }

    /// Abandons the old layout if the text or width has changed. Asks SwiftUI to measure again only once the final
    /// height is ready.
    private func continueLayout(in view: NSTextView, width: CGFloat, revision expected: Int) {
        DispatchQueue.main.asyncAfter(deadline: .now() + Layout.fileLayoutDelay) { [weak self, weak view] in
            guard let self, let view, self.revision == expected,
                let manager = view.layoutManager, let container = view.textContainer,
                let length = view.textStorage?.length
            else { return }
            let start = manager.firstUnlaidCharacterIndex()
            if start < length {
                manager.ensureLayout(forCharacterRange: NSRange(location: start, length: min(Layout.fileLayoutBatch, length - start)))
            }
            (view as? FileTextNSView)?.reportMarked()
            if manager.firstUnlaidCharacterIndex() < length && manager.firstUnlaidCharacterIndex() > start {
                self.continueLayout(in: view, width: width, revision: expected)
            } else {
                self.measured = (width, ceil(manager.usedRect(for: container).height))
                view.invalidateIntrinsicContentSize()
            }
        }
    }

    /// Restores the reading position after the current layout pass once the view has its actual size. Widths SwiftUI
    /// tries during measurement don't trigger scrolling directly.
    func restore(in view: NSTextView) {
        guard reading != nil, !restoring else { return }
        restoring = true
        DispatchQueue.main.async { [weak self, weak view] in
            guard let self else { return }
            self.restoring = false
            guard let view, let reading = self.reading,
                let manager = view.layoutManager,
                reading.character < (view.textStorage?.length ?? 0)
            else { return }
            manager.ensureLayout(forCharacterRange: NSRange(location: reading.character, length: 1))
            let glyph = manager.glyphIndexForCharacter(at: reading.character)
            let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            self.reading = nil
            view.scroll(NSPoint(x: view.visibleRect.minX, y: line.minY + reading.offset))
        }
    }

    /// Records the character and offset within the line at the top of the viewport when that point falls inside the
    /// text. No restoration is needed above the title or when the entire text is out of view.
    private func anchor(in view: NSTextView) -> (character: Int, offset: CGFloat)? {
        let visible = view.visibleRect
        guard !visible.isEmpty, visible.minY > 0,
            let manager = view.layoutManager, let container = view.textContainer,
            manager.numberOfGlyphs > 0
        else { return nil }
        let glyph = manager.glyphIndex(for: NSPoint(x: 0, y: visible.minY), in: container)
        guard glyph < manager.numberOfGlyphs else { return nil }
        let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        return (manager.characterIndexForGlyph(at: glyph), visible.minY - line.minY)
    }
}

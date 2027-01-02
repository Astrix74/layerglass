// Tests TextKit's width cache, selection, and reading position. All text is built in memory. The tests open no windows
// and read no configuration.

import AppKit
import Testing

@testable import Layerglass

@MainActor
struct FileTextLayoutTests {
    /// A text view with many wrapped lines and a layout manager that counts full-document measurements.
    private func textView() -> (NSTextView, CountingLayoutManager) {
        let storage = NSTextStorage(
            string: String(repeating: "A long line with enough words to wrap at several different panel widths.\n", count: 500),
            attributes: [.font: NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)])
        let manager = CountingLayoutManager()
        let container = NSTextContainer(size: .zero)
        container.lineFragmentPadding = 0
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        let view = NSTextView(frame: .zero, textContainer: container)
        view.textContainerInset = .zero
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        return (view, manager)
    }

    @Test func repeatedMeasurementsAtTheSameWidthReuseTheHeightAndSelection() {
        let (view, manager) = textView()
        let layout = FileTextLayout()
        let narrow = layout.height(width: 400, in: view)
        let measurements = manager.measurements
        view.setSelectedRange(NSRange(location: 50, length: 130))
        for _ in 0..<100 { #expect(layout.height(width: 400, in: view) == narrow) }
        #expect(manager.measurements == measurements)
        #expect(layout.height(width: 700, in: view) < narrow)
        #expect(manager.measurements == measurements + 1)
        #expect(view.selectedRange() == NSRange(location: 50, length: 130))
    }

    @Test func aFinalReflowKeepsTheReadCharacterAtTheTopOfTheViewport() async throws {
        let (view, manager) = textView()
        let layout = FileTextLayout()
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
        view.setFrameSize(NSSize(width: 400, height: layout.height(width: 400, in: view)))
        scroll.documentView = view
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 2005))
        let container = try #require(view.textContainer)
        let glyph = manager.glyphIndex(for: NSPoint(x: 0, y: view.visibleRect.minY), in: container)
        let character = manager.characterIndexForGlyph(at: glyph)
        let before = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let offset = view.visibleRect.minY - before.minY
        view.setSelectedRange(NSRange(location: character, length: 30))

        view.setFrameSize(NSSize(width: 700, height: layout.height(width: 700, in: view)))
        layout.restore(in: view)
        // Restoration runs after this AppKit layout pass. Give the main queue a chance to run.
        try await Task.sleep(for: .milliseconds(10))
        let finalGlyph = manager.glyphIndexForCharacter(at: character)
        let after = manager.lineFragmentRect(forGlyphAt: finalGlyph, effectiveRange: nil)
        #expect(abs(view.visibleRect.minY - after.minY - offset) < 1)
        #expect(view.selectedRange() == NSRange(location: character, length: 30))
    }
}

/// Records explicit requests to lay out the entire document to verify that measurements at the same width reuse the
/// height.
private final class CountingLayoutManager: NSLayoutManager {
    /// The number of full-document layout requests received.
    var measurements = 0

    override func ensureLayout(for container: NSTextContainer) {
        measurements += 1
        super.ensureLayout(for: container)
    }
}

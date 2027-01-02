// When focus enters a nested scroll view, every enclosing scroll view must scroll into position.
import AppKit
import Testing

@testable import Layerglass

@MainActor
struct FocusScrollingTests {
    private final class Page: NSView {
        override var isFlipped: Bool { true }
    }

    private func scroll(_ frame: NSRect, content: NSSize) -> NSScrollView {
        let view = NSScrollView(frame: frame)
        view.documentView = Page(frame: NSRect(origin: .zero, size: content))
        return view
    }

    @Test func aControlInsideASidewaysScrollerIsRevealedByTheOuterOne() throws {
        let outer = scroll(NSRect(x: 0, y: 0, width: 300, height: 200), content: NSSize(width: 300, height: 1100))
        let inner = scroll(NSRect(x: 0, y: 0, width: 300, height: 1100), content: NSSize(width: 900, height: 1100))
        outer.documentView?.addSubview(inner)
        let control = NSView(frame: NSRect(x: 500, y: 700, width: 100, height: 30))
        inner.documentView?.addSubview(control)
        #expect(control.visibleRect.intersection(control.bounds).isEmpty)
        control.reveal(control.bounds.insetBy(dx: 0, dy: -40))
        #expect(control.visibleRect.contains(control.bounds))
        let position = outer.contentView.bounds.origin
        #expect(position.y == 570)
        control.reveal(control.bounds)
        #expect(outer.contentView.bounds.origin == position)
    }
}

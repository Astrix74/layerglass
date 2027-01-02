// With Keyboard Navigation enabled, users can reach and open imports, masked values, and end-of-line descriptions in
// the body using only the keyboard.

import AppKit
import Testing

@testable import Layerglass

@MainActor
struct FileTextFocusTests {
    /// Records the marks the user clicks.
    private final class Clicks: NSObject, NSTextViewDelegate {
        var links: [String] = []

        func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
            links.append(String(describing: link))
            return true
        }
    }

    /// Two lines of text. The first has a masked value and the second ends with a description linked to an item.
    private func view(_ clicks: Clicks, navigates: Bool) -> FileTextNSView {
        let marks = [
            Mark(line: 1, start: 4, end: 7, kind: .secret, secret: 0, key: nil, note: nil, defines: nil, item: nil, file: nil),
            Mark(line: 2, start: 0, end: 4, kind: .defines, secret: nil, key: nil, note: nil, defines: .hooks, item: "hook", file: nil),
        ]
        let file = FileView(id: "f", revision: "r", state: .text, text: "key •••\nhook", marks: marks, tokens: [])
        let content = FileTextContent.make(
            view: file, lines: FileLines(view: file), role: .userSettings, tool: .claudeCode, from: 1, highlight: nil,
            palette: FileTextContent.Palette()
        ) { _ in nil }
        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        let container = FileTextContainer(size: .zero)
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        let view = FileTextNSView(frame: NSRect(x: 0, y: 0, width: 500, height: 200), textContainer: container)
        view.delegate = clicks
        view.navigatesByKeyboard = { navigates }
        view.show(
            content,
            key: .init(
                version: "f|r", role: .userSettings, tool: .claudeCode, from: 1, highlight: nil, marks: marks, destinations: ["hook"],
                revealed: []))
        return view
    }

    private func key(_ characters: String, shift: Bool = false) throws -> NSEvent {
        try #require(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: shift ? .shift : [], timestamp: 0, windowNumber: 0, context: nil,
                characters: characters, charactersIgnoringModifiers: characters, isARepeat: false, keyCode: 0))
    }

    @Test func tabStopsAtEachPlaceAndThenLeavesTheText() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        var opened: [String] = []
        view.onItem = { opened.append($0) }

        #expect(view.moveFocus(with: try key("\t")))
        #expect(view.focusedStop == .mark(line: 1, start: 4, kind: .secret))
        #expect(!view.focusRingMaskBounds.isEmpty)
        #expect(view.moveFocus(with: try key("\r")))
        #expect(clicks.links == ["layerglass-mark:0"])

        #expect(view.moveFocus(with: try key("\t")))
        #expect(view.focusedStop == .notes(line: 2))
        #expect(view.moveFocus(with: try key(" ")))
        #expect(opened == ["hook"])

        #expect(!view.moveFocus(with: try key("\t")))
        #expect(view.focusedStop == nil)
        #expect(view.focusRingMaskBounds.isEmpty)
    }

    @Test func shiftTabEntersFromTheEndAndLeavesFromTheStart() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        view.enterByKeyboard(.selectingPrevious)
        #expect(view.focusedStop == .notes(line: 2))
        #expect(view.moveFocus(with: try key("\u{19}", shift: true)))
        #expect(view.focusedStop == .mark(line: 1, start: 4, kind: .secret))
        #expect(!view.moveFocus(with: try key("\u{19}", shift: true)))
        #expect(view.focusedStop == nil)
    }

    @Test func aMouseClickOrTheSystemSettingBeingOffNeverStopsAnywhere() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        view.enterByKeyboard(.directSelection)
        #expect(view.focusedStop == nil)
        let off = self.view(clicks, navigates: false)
        off.enterByKeyboard(.selectingNext)
        #expect(off.focusedStop == nil)
        #expect(!off.moveFocus(with: try key("\t")))
    }

    /// Two imports followed by a masked value on one line. `first` describes the current state of the first import.
    private func imports(first: MarkKind) -> [Mark] {
        [
            Mark(
                line: 1, start: 0, end: 5, kind: first, secret: nil, key: nil, note: nil, defines: nil, item: nil,
                file: first == .import ? "a" : nil),
            Mark(line: 1, start: 6, end: 11, kind: .import, secret: nil, key: nil, note: nil, defines: nil, item: nil, file: "b"),
            Mark(line: 1, start: 12, end: 15, kind: .secret, secret: 0, key: nil, note: nil, defines: nil, item: nil, file: nil),
        ]
    }

    /// Updates the view to display `marks`. The revealed original value is `secret`.
    private func show(_ marks: [Mark], in view: FileTextNSView, revision: String = "r", secret: String? = nil) {
        let file = FileView(id: "f", revision: revision, state: .text, text: "@a.md @b.md •••", marks: marks, tokens: [])
        let content = FileTextContent.make(
            view: file, lines: FileLines(view: file), role: nil, tool: .claudeCode, from: 1, highlight: nil,
            palette: FileTextContent.Palette()
        ) { _ in secret }
        view.show(
            content,
            key: .init(
                version: "f|\(revision)", role: nil, tool: .claudeCode, from: 1, highlight: nil, marks: marks, destinations: [],
                revealed: secret == nil ? [] : ["0"]))
    }

    @Test func theFocusStaysOnTheSameImportWhenAnEarlierOneDisappears() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        show(imports(first: .import), in: view)
        view.enterByKeyboard(.selectingNext)
        #expect(view.moveFocus(with: try key("\t")))
        show(imports(first: .missing), in: view)
        #expect(view.focusedStop == .mark(line: 1, start: 6, kind: .import))
        #expect(view.moveFocus(with: try key("\r")))
        #expect(clicks.links == ["layerglass-mark:1"])
    }

    @Test func theFocusIsDroppedWhenItsPlaceCanNoLongerBeOpened() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        show(imports(first: .import), in: view)
        view.enterByKeyboard(.selectingNext)
        show(imports(first: .missing), in: view)
        #expect(view.focusedStop == nil)
        #expect(!view.moveFocus(with: try key("\r")))
        view.enterByKeyboard(.selectingPrevious)
        show(imports(first: .missing), in: view, revision: "changed")
        #expect(view.focusedStop == nil)
        #expect(clicks.links.isEmpty)
    }

    @Test func aValueCanBeShownAndHiddenAgainFromTheSamePlace() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        show(imports(first: .import), in: view)
        view.enterByKeyboard(.selectingPrevious)
        #expect(view.moveFocus(with: try key("\r")))
        show(imports(first: .import), in: view, secret: "a much longer value")
        #expect(view.moveFocus(with: try key("\r")))
        #expect(clicks.links == ["layerglass-mark:2", "layerglass-mark:2"])
    }

    @Test func returningFocusDirectlyContinuesFromTheSamePlace() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        view.enterByKeyboard(.selectingNext)
        let window = NSWindow(contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.contentView = NSView(frame: view.frame)
        window.contentView?.addSubview(view)
        defer { window.close() }
        #expect(window.makeFirstResponder(view))
        #expect(window.makeFirstResponder(nil))
        #expect(window.makeFirstResponder(view))
        #expect(view.focusedStop == .mark(line: 1, start: 4, kind: .secret))
    }

    @Test func aLinkThatCannotBeOpenedIsSkipped() throws {
        let clicks = Clicks()
        let view = view(clicks, navigates: true)
        var marks = imports(first: .link)
        marks[0].file = nil
        show(marks, in: view)
        view.enterByKeyboard(.selectingNext)
        #expect(view.focusedStop == .mark(line: 1, start: 6, kind: .import))
    }
}

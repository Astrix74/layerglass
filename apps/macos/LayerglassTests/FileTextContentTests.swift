// Checks the line starts, end-of-line descriptions, and clickable annotations passed to the text view. Arbitrary URLs
// in the body remain plain text.

import AppKit
import Testing

@testable import Layerglass

@MainActor
struct FileTextContentTests {
    /// Creates an annotation for the specified line and UTF-16 range.
    private func mark(
        _ line: UInt32, _ start: UInt32, _ end: UInt32, _ kind: MarkKind, secret: UInt32? = nil,
        key: String? = nil, note: String? = nil, defines: KindId? = nil, item: String? = nil
    ) -> Mark {
        Mark(
            line: line, start: start, end: end, kind: kind, secret: secret, key: key,
            note: note.map { Bilingual(en: $0, zh: $0) }, defines: defines, item: item, file: nil)
    }

    /// Builds the content to draw from the supplied body and annotations.
    private func content(
        _ text: String, marks: [Mark], from: UInt32 = 1, revealed: [UInt32: String] = [:]
    ) -> FileTextContent {
        let view = FileView(id: "f", revision: "r", state: .text, text: text, marks: marks, tokens: [])
        return FileTextContent.make(
            view: view, lines: FileLines(view: view), role: .userSettings, tool: .claudeCode, from: from, highlight: nil,
            palette: FileTextContent.Palette()
        ) { revealed[$0] }
    }

    /// Collects links in the text view in reading order.
    private func links(in text: NSAttributedString) -> [String] {
        var found: [String] = []
        text.enumerateAttribute(.link, in: NSRange(location: 0, length: text.length)) { value, _, _ in
            if let value { found.append(String(describing: value)) }
        }
        return found
    }

    @Test func bothTransportDeclarationsGetOneNoteOnEachAffectedLine() {
        let first = DiagnosticSource(file: "config", item: "server", lines: Lines(from: 3, to: 3))
        let other = DiagnosticSource(file: "config", item: "server", lines: Lines(from: 2, to: 2))
        let issue = ConfigurationDiagnostic(
            id: "reason", kind: .codexMcp, state: .problem, reason: .transportConflict, target: nil,
            source: first, related: [other, first], aliases: [], affected: [], blocksConfiguration: false)
        #expect(issue.lines(in: "config") == [2, 3])
        #expect(DiagnosticIndex([issue]).files["config"]?.count == 1)
    }

    @Test func theTextIsTheFilesOwnLinesAndTheNotesStayOutOfIt() {
        let drawn = content(
            "{\n  \"hooks\": {}\n}", marks: [mark(2, 2, 9, .defines, defines: .hooks, item: "item-1")])
        // Selecting all and copying should reproduce the original body exactly.
        #expect(drawn.text.string == "{\n  \"hooks\": {}\n}")
        #expect(drawn.lineStarts == [0, 2, 16])
        // The annotation at the end of the second line keeps the corresponding item ID so the source can be opened.
        #expect(drawn.labels[2]?.entries.first?.item == "item-1")
        #expect(drawn.labels.count == 1)
    }

    @Test func anOrdinaryScriptStaysInOneContinuousTextView() {
        let script = String(repeating: "printf 'example line with several arguments'\n", count: 147)
        let sections = FileTextSections(content(script, marks: []))
        #expect(script.utf16.count > Layout.fileLayoutBatch)
        #expect(sections.ranges.count == 1)
        #expect(sections.content(at: 0).text.string == script)
    }

    @Test func aSingleLongLineStillLimitsTheSizeOfOneLayout() {
        let text = String(repeating: "x", count: Layout.fileLayoutBatch + 1)
        let sections = FileTextSections(content(text, marks: []))
        #expect(sections.ranges.count == 2)
    }

    @Test func pagingARichFilePreservesComposedCharactersMarksPhysicalLinesAndTheLastField() throws {
        let joined = "1234567👩🏽‍💻ABCDEFGHIJKLM\n尾项\n"
        let source = content(joined, marks: [mark(2, 0, 2, .defines, defines: .hooks, item: "last")])
        let sections = FileTextSections(source, limit: 8, threshold: 8)
        let parts = sections.ranges.indices.map { sections.content(at: $0) }
        #expect(parts.count > 2)
        #expect(parts.map(\.text.string).joined() == joined)
        #expect(parts.contains { $0.text.string.contains("👩🏽‍💻") })
        #expect(parts.first?.firstLine == 1)
        let last = sections.content(at: sections.index(for: 2))
        #expect(last.labels[2]?.entries.first?.item == "last")
        #expect(last.text.string.contains("尾项"))
        #expect(parts.last?.lineStarts.last == parts.last?.text.length)
    }

    @Test func selectingAllInOneSectionCopiesTheWholeDisplayedFileWithoutRevealingMaskedValues() throws {
        let plain = "first\n••••••••\nlast"
        let drawn = content(plain, marks: [mark(2, 0, 8, .secret, secret: 0)])
        let sections = FileTextSections(drawn, limit: 8, threshold: 8)
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        let container = FileTextContainer(size: NSSize(width: 400, height: 600))
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
        let text = FileTextNSView(frame: NSRect(x: 0, y: 0, width: 400, height: 600), textContainer: container)
        let key = FileTextArea.ContentKey(
            version: "version", role: nil, tool: nil, from: 1, highlight: nil,
            marks: [], destinations: [], revealed: [])
        text.show(sections.content(at: 0), key: key)
        text.fullText = drawn.text
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        #expect(!text.copyWholeSelection(to: board))
        text.selectAll(nil)
        #expect(text.copyWholeSelection(to: board))
        #expect(board.string(forType: .string) == plain)
        text.setSelectedRange(NSRange(location: 0, length: 2))
        #expect(!text.copyWholeSelection(to: board))
        text.setSelectedRange(NSRange(location: 0, length: text.string.utf16.count))
        #expect(!text.copyWholeSelection(to: board))
        let last = sections.ranges.count - 1
        text.show(sections.content(at: last), key: key.onSection(last))
        #expect(!text.copyWholeSelection(to: board))
    }

    @Test func compactSettingsExposeEveryExplanationAndOpenItsItemAtEitherPanelWidth() throws {
        let source = "{\"model\":\"example\",\"effortLevel\":\"high\",\"unknown\":true}"
        let marks = [
            mark(1, 1, 8, .key, key: "model", note: "Which model answers", item: "first"),
            mark(1, 19, 32, .key, key: "effortLevel", note: "How hard it thinks", item: "second"),
            mark(1, 40, 49, .key, key: "unknown"),
        ]
        let drawn = content(source, marks: marks)
        let notes = try #require(drawn.labels[1])
        #expect(drawn.text.string == source)
        #expect(notes.entries.map(\.name) == ["model", "effortLevel", "unknown"])
        #expect(
            notes.entries.map(\.text) == [
                "Which model answers", "How hard it thinks", String(localized: "Not in the docs"),
            ])

        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        let container = FileTextContainer(size: .zero)
        container.lineFragmentPadding = 0
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        let view = FileTextNSView(frame: .zero, textContainer: container)
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        let key = FileTextArea.ContentKey(
            version: "f|same", role: nil, tool: nil, from: 1, highlight: nil,
            marks: marks, destinations: ["first", "second"], revealed: [])
        view.show(drawn, key: key)
        view.setSelectedRange(NSRange(location: 1, length: 7))
        view.show(
            drawn,
            key: .init(
                version: key.version, role: key.role, tool: key.tool, from: key.from, highlight: nil,
                marks: marks, destinations: ["first"], revealed: []))
        #expect(view.selectedRange() == NSRange(location: 1, length: 7))
        // Set the native view's actual size just as the window does when the user drags the column edge.
        view.setFrameSize(NSSize(width: 700, height: 200))
        let wide = view.height(forWidth: 700)
        view.setFrameSize(NSSize(width: 160, height: 200))
        #expect(view.height(forWidth: 160) > wide)
        for width: CGFloat in [160, 700] {
            view.setFrameSize(NSSize(width: width, height: view.height(forWidth: width)))
            manager.ensureLayout(for: container)
            let y = manager.lineFragmentRect(forGlyphAt: 0, effectiveRange: nil).midY
            #expect(view.label(at: NSPoint(x: width - 1, y: y))?.entries == notes.entries)
            #expect(view.label(at: NSPoint(x: 0, y: y)) == nil)
        }
        var opened: [String] = []
        view.onItem = { opened.append($0) }
        let menu = view.menu(for: notes)
        #expect(menu.items.map(\.title) == ["model", "effortLevel", "unknown"])
        #expect(menu.items.map(\.subtitle) == notes.entries.map(\.text))
        #expect(!menu.items[2].isEnabled)
        menu.performActionForItem(at: 1)
        menu.performActionForItem(at: 0)
        #expect(opened == ["second", "first"])
    }

    @Test func aShortcutThatRunsACommandHasNoNote() {
        let command = mark(1, 0, 8, .key, key: "command:deploy")
        #expect(command.lineLabel(role: .keybindings, tool: .claudeCode) == nil)
        #expect(command.lineLabel(role: nil, tool: .claudeCode) == String(localized: "Not in the docs"))
    }

    @Test func aLinkIsOnlyEverOneOfLayerglasssOwnMarks() {
        // The input contains both an import declaration and a URL in the body.
        let drawn = content(
            "See @~/notes.md and https://example.com/x", marks: [mark(1, 4, 15, .import, item: "notes")])
        // The import links to annotation 0. The URL in the body stays plain text.
        #expect(links(in: drawn.text) == ["layerglass-mark:0"])
        // A file that exists but wasn't read this time has no target to open.
        #expect(links(in: content("See @~/notes.md", marks: [mark(1, 4, 15, .import)]).text).isEmpty)
    }

    @Test func aBodyStartsAtItsOwnLineAndAnEmptyFileIsOneEmptyLine() {
        let body = content("---\nname: x\n---\n# Title\ntext", marks: [], from: 4)
        #expect(body.text.string == "# Title\ntext")
        #expect(body.firstLine == 4)
        #expect(body.lineStarts == [0, 8])
        let empty = content("", marks: [])
        #expect(empty.text.string.isEmpty)
        #expect(empty.lineStarts == [0])
    }

    @Test func aRevealedSecretTakesThePlaceOfItsMask() {
        let masked = content("TOKEN=••••••••", marks: [mark(1, 6, 14, .secret, secret: 0)])
        #expect(masked.text.string == "TOKEN=••••••••")
        let shown = content(
            "TOKEN=••••••••", marks: [mark(1, 6, 14, .secret, secret: 0)], revealed: [0: "abc-123"])
        #expect(shown.text.string == "TOKEN=abc-123")
        // The same annotation handles clicks on a value whether it's masked or visible.
        #expect(links(in: shown.text) == ["layerglass-mark:0"])
    }
}

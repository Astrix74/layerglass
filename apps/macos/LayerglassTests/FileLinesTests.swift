// Splits the body into lines and segments at the UTF-16 offsets supplied by the core. Covers Chinese text, emoji, and
// the body following Markdown metadata.

import Testing

@testable import Layerglass

struct FileLinesTests {
    /// Creates a highlight token from a line number, UTF-16 start and end offsets, and a kind.
    private func token(_ line: UInt32, _ start: UInt32, _ end: UInt32, _ kind: TokenKind) -> Token {
        Token(line: line, start: start, end: end, kind: kind)
    }

    /// Creates an interactive annotation from a line number, UTF-16 start and end offsets, and a kind.
    private func mark(_ line: UInt32, _ start: UInt32, _ end: UInt32, _ kind: MarkKind) -> Mark {
        Mark(line: line, start: start, end: end, kind: kind, secret: nil, key: nil, note: nil, defines: nil, item: nil, file: nil)
    }

    @Test func segmentsCutAtUtf16PositionsSoChineseAndEmojiStayWhole() {
        // The emoji takes two UTF-16 code units and each Chinese character takes one.
        let line = "😀 中文 key"
        let tokens = [token(1, 0, 2, .string), token(1, 3, 5, .key)]
        let segments = FileLines.segments(line: line, tokens: tokens, marks: [(0, mark(1, 6, 9, .link))])
        #expect(segments.map(\.text) == ["😀", " ", "中文", " ", "key"])
        #expect(segments[0].token == .string)
        #expect(segments[2].token == .key)
        #expect(segments[4].mark == 0)
    }

    @Test func aRevealedSecretShowsOnceEvenWhenHighlightingCutsItInTwo() {
        // The mask spans offsets 6 to 14. One syntax token ends inside that range.
        let line = "TOKEN=••••••••;"
        let tokens = [token(1, 0, 10, .key), token(1, 10, 14, .string)]
        let segments = FileLines.segments(line: line, tokens: tokens, marks: [(0, mark(1, 6, 14, .secret))])
        #expect(segments.map(\.text) == ["TOKEN=", "••••", "••••", ";"])
        #expect(segments.map(\.mark) == [nil, 0, 0, nil])
        // Keep each segment's text while masked. On reveal, put the full original value in the first segment only.
        #expect(FileLines.shownTexts(segments) { _ in nil } == ["TOKEN=", "••••", "••••", ";"])
        #expect(FileLines.shownTexts(segments) { $0 == 0 ? "abc-123" : nil } == ["TOKEN=", "abc-123", "", ";"])
    }

    @Test func positionsPastTheEndOfTheLineStopThere() {
        let segments = FileLines.segments(line: "ab", tokens: [token(1, 1, 99, .comment)], marks: [])
        #expect(segments.map(\.text) == ["a", "b"])
        #expect(segments[1].token == .comment)
    }

    @Test func aMarkdownBodyStartsAfterItsHeaderAndBlankLines() {
        let view = FileView(
            id: "f", revision: "r", state: .text, text: "---\nname: x\n---\n\n# Title\nbody", marks: [], tokens: [])
        #expect(FileLines(view: view).bodyStart() == 5)
        let plain = FileView(id: "f", revision: "r", state: .text, text: "# Title\nbody", marks: [], tokens: [])
        #expect(FileLines(view: plain).bodyStart() == 1)
    }

    @Test func keyAndDefinitionMarksGoAtTheEndOfTheLineNotInTheText() {
        let view = FileView(
            id: "f", revision: "r", state: .text, text: "{\n  \"model\": \"opus\"\n}",
            marks: [mark(2, 2, 9, .key), mark(2, 11, 17, .secret)], tokens: [])
        let lines = FileLines(view: view)
        #expect(lines.trailing[2]?.map(\.index) == [0])
        #expect(lines.segments(of: 2).compactMap(\.mark) == [1])
    }
}

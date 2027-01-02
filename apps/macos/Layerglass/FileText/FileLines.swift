// Splits the file into lines, then splits each line at syntax highlighting and mark boundaries for rendering one line
// at a time. Positions use UTF-16, just like the core's `Token` and `Mark`, so marks align even on lines with Chinese
// characters and emoji. This is just the data. `FileTextView` draws it.

import Foundation

/// Part of a line, with its text, syntax color, and any mark that covers it.
struct LineSegment: Equatable, Sendable {
    /// The text in this segment.
    let text: String
    /// The syntax token kind, or `nil` outside highlighted spans.
    let token: TokenKind?
    /// The index in `FileView.marks` of the inline mark covering this segment. Inline marks identify secrets, imports,
    /// links, folders, missing targets, and format errors. Key and definition marks appear at the end of the line
    /// instead.
    let mark: Int?
}

/// A file split into lines.
struct FileLines: Sendable {
    /// The text of each line, starting with line 1.
    let lines: [String]
    /// Items reachable from the text, collected while splitting lines in the background.
    let destinations: Set<String>
    /// Syntax highlighting by line number.
    private let tokens: [UInt32: [Token]]
    /// Inline marks by line number, with their indices in `FileView.marks`.
    private let inline: [UInt32: [(index: Int, mark: Mark)]]
    /// End-of-line marks for key descriptions and definitions, grouped by line number with their indices.
    let trailing: [UInt32: [(index: Int, mark: Mark)]]

    /// Splits the `view` read by the core into lines.
    init(view: FileView) {
        lines = view.text.isEmpty ? [] : view.text.components(separatedBy: "\n")
        destinations = Set(view.marks.compactMap(\.item))
        tokens = Dictionary(grouping: view.tokens, by: \.line)
        var inline: [UInt32: [(index: Int, mark: Mark)]] = [:]
        var trailing: [UInt32: [(index: Int, mark: Mark)]] = [:]
        for (index, mark) in view.marks.enumerated() {
            switch mark.kind {
            case .key, .defines: trailing[mark.line, default: []].append((index, mark))
            case .secret, .import, .link, .folder, .missing, .error: inline[mark.line, default: []].append((index, mark))
            }
        }
        self.inline = inline
        self.trailing = trailing
    }

    /// Returns the segments of line `number`, counting from 1.
    func segments(of number: UInt32) -> [LineSegment] {
        guard number >= 1, Int(number) <= lines.count else { return [] }
        return Self.segments(
            line: lines[Int(number) - 1], tokens: tokens[number] ?? [], marks: inline[number] ?? [])
    }

    /// Splits `line` at the boundaries of `tokens` and `marks`. Counts positions in UTF-16 and clamps out-of-range
    /// positions to the end of the line. The first mark wins where marks overlap.
    static func segments(line: String, tokens: [Token], marks: [(index: Int, mark: Mark)]) -> [LineSegment] {
        guard !line.isEmpty else { return [] }
        if tokens.isEmpty && marks.isEmpty { return [LineSegment(text: line, token: nil, mark: nil)] }
        let utf16 = line.utf16
        let length = utf16.count
        // Keep the original array index on each event so the first registered mark still takes precedence where ranges
        // overlap.
        typealias Edge = (position: Int, index: Int, token: Bool, starts: Bool)
        var edges: [Edge] = []
        edges.reserveCapacity(2 * (tokens.count + marks.count))
        func add(_ from: UInt32, _ to: UInt32, _ index: Int, token: Bool) {
            let start = min(Int(from), length)
            let end = min(Int(to), length)
            guard start < end else { return }
            edges.append((start, index, token, true))
            edges.append((end, index, token, false))
        }
        for (index, token) in tokens.enumerated() { add(token.start, token.end, index, token: true) }
        for (index, entry) in marks.enumerated() { add(entry.mark.start, entry.mark.end, index, token: false) }
        edges.sort { $0.position < $1.position }
        var activeTokens = IndexSet()
        var activeMarks = IndexSet()
        var cursor = utf16.startIndex
        var position = 0
        var event = 0
        var segments: [LineSegment] = []
        segments.reserveCapacity(edges.count + 1)
        while position < length {
            while event < edges.count && edges[event].position == position {
                let edge = edges[event]
                if edge.token {
                    if edge.starts { activeTokens.insert(edge.index) } else { activeTokens.remove(edge.index) }
                } else {
                    if edge.starts { activeMarks.insert(edge.index) } else { activeMarks.remove(edge.index) }
                }
                event += 1
            }
            let next = event < edges.count ? edges[event].position : length
            let end = utf16.index(cursor, offsetBy: next - position)
            segments.append(
                LineSegment(
                    text: String(decoding: utf16[cursor..<end], as: UTF16.self),
                    token: activeTokens.first.map { tokens[$0].kind }, mark: activeMarks.first.map { marks[$0].index }))
            cursor = end
            position = next
        }
        return segments
    }

    /// Returns the text to display for each of a line's `segments`. Given a mark index, `value` returns the original
    /// value of a revealed secret or `nil` for unrevealed secrets and other marks, leaving those segments unchanged.
    /// Syntax highlighting can split a masked value across several segments. Shows the original only in the first and
    /// leaves the rest empty to avoid repeating it.
    static func shownTexts(_ segments: [LineSegment], value: (Int) -> String?) -> [String] {
        // Marks whose original values already appear on this line.
        var written: Set<Int> = []
        return segments.map { segment in
            guard let index = segment.mark, let value = value(index) else { return segment.text }
            return written.insert(index).inserted ? value : ""
        }
    }

    /// Returns the first nonblank line after the opening and closing `---` delimiters. Falls back to line 1 if the
    /// front matter is absent or has no body. The detail column lists front matter fields separately.
    func bodyStart() -> UInt32 {
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---",
            let close = lines.dropFirst().firstIndex(where: { $0.trimmingCharacters(in: .whitespaces) == "---" })
        else { return 1 }
        var next = close + 1
        while next < lines.count, lines[next].trimmingCharacters(in: .whitespaces).isEmpty {
            next += 1
        }
        return next < lines.count ? UInt32(next + 1) : 1
    }
}

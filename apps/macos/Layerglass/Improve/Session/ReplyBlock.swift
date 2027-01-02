// Splits an agent's Markdown reply into text, headings, list items, quotes, code, tables, and separators using the
// system's `AttributedString` parser.
import Foundation

/// One block of a reply. Session records are untrusted, so the text contains no clickable links.
enum ReplyBlock: Equatable, Sendable {
    case text(AttributedString)
    case heading(AttributedString)
    /// The `marker` is a bullet or number, omitted from the second paragraph of the same item. The nesting level is
    /// `depth`, starting at 0 for the outermost list.
    case item(AttributedString, marker: String?, depth: Int)
    case quote(AttributedString)
    case code(String)
    /// Cells by row, with the header in the first row.
    case table([[AttributedString]])
    case rule
}

extension ReplyBlock {
    private static let options = AttributedString.MarkdownParsingOptions(
        interpretedSyntax: .full, failurePolicy: .returnPartiallyParsedIfPossible)

    /// Parses the entire reply at once because reference link URLs can appear anywhere. Parsing time scales linearly
    /// with length. A 23 KB reply takes about 70 milliseconds, so parsing belongs off the main thread. Cancellation
    /// leaves an incomplete result. If parsing fails, treats the whole reply as plain text.
    static func parse(_ markdown: String) -> [Self] {
        // Once the system parser starts, it can't be stopped.
        guard !Task.isCancelled else { return [] }
        guard let parsed = try? AttributedString(markdown: markdown, options: options) else {
            return [.text(AttributedString(markdown))]
        }
        var blocks: [Self] = []
        // List items whose markers have already been written.
        var marked = Set<Int>()
        var table: ReplyTable?
        for (intent, range) in parsed.runs[\.presentationIntent] {
            if Task.isCancelled { return blocks }
            let piece = parsed[range]
            // Components run from innermost to outermost, starting with the block itself.
            let nesting = intent?.components ?? []
            if case .tableCell(let column) = nesting.first?.kind {
                guard nesting.count > 2, case .table(let columns) = nesting[2].kind, column < columns.count else { continue }
                if table?.identity != nesting[2].identity {
                    if let table { blocks.append(table.block) }
                    table = ReplyTable(identity: nesting[2].identity, columns: columns.count)
                }
                // The header is row 0.
                let row = if case .tableRow(let index) = nesting[1].kind { index } else { 0 }
                table?.cells.append((row, column, words(piece)))
                continue
            }
            if let done = table {
                blocks.append(done.block)
                table = nil
            }
            switch nesting.first?.kind {
            case .header: blocks.append(.heading(words(piece)))
            case .thematicBreak: blocks.append(.rule)
            case .codeBlock:
                let code = String(piece.characters)
                blocks.append(.code(code.last?.isNewline == true ? String(code.dropLast()) : code))
            default:
                if let index = nesting.firstIndex(where: { $0.kind.ordinal != nil }), let ordinal = nesting[index].kind.ordinal {
                    let ordered = nesting.dropFirst(index + 1).first?.kind == .orderedList
                    let first = marked.insert(nesting[index].identity).inserted
                    let marker = first ? ordered ? "\(ordinal)." : "•" : nil
                    blocks.append(.item(words(piece), marker: marker, depth: nesting.count { $0.kind.ordinal != nil } - 1))
                } else if nesting.contains(where: { $0.kind == .blockQuote }) {
                    blocks.append(.quote(words(piece)))
                } else {
                    blocks.append(.text(words(piece)))
                }
            }
        }
        if let table { blocks.append(table.block) }
        return blocks
    }

    /// Preserves bold, italics, inline code, and original line breaks. Appends the URL after the link text when they
    /// differ.
    private static func words(_ piece: AttributedSubstring) -> AttributedString {
        var result = AttributedString()
        for (link, range) in piece.runs[\.link] {
            for run in piece[range].runs {
                if Task.isCancelled { return result }
                let soft = run.inlinePresentationIntent?.contains(.softBreak) == true
                var part = soft ? AttributedString("\n") : AttributedString(piece[run.range])
                part.link = nil
                part.imageURL = nil
                part.presentationIntent = nil
                result += part
            }
            if let link, ["http", "https"].contains(link.scheme?.lowercased()), link.absoluteString != String(piece[range].characters) {
                result += AttributedString(" (\(link.absoluteString))")
            }
        }
        while result.characters.last?.isNewline == true { result.characters.removeLast() }
        return references(result)
    }

    /// Matches annotation numbers in replies to cards for selected text. Runs after Markdown block parsing and leaves
    /// code, unknown directives, and ordinary links unchanged.
    static func references(_ text: AttributedString) -> AttributedString {
        guard text.characters.contains(":") else { return text }
        let marker = #/:codex-annotation\[index="([1-9][0-9]{0,5})"(?: id="[A-Za-z0-9_-]{1,128}")?\]/#
        var result = AttributedString()
        for run in text.runs {
            let part = text[run.range]
            let raw = String(part.characters)
            if run.inlinePresentationIntent?.contains(.code) != true, run.link == nil, raw.contains(":codex-annotation[") {
                let shown = raw.replacing(marker) { match in
                    String(localized: "Annotation \(Int(match.1) ?? 1)")
                }
                result += AttributedString(shown, attributes: run.attributes)
            } else {
                result += AttributedString(part)
            }
        }
        return result
    }
}

extension PresentationIntent.Kind {
    /// The item's position in the list, or `nil` outside a list item.
    fileprivate var ordinal: Int? { if case .listItem(let ordinal) = self { ordinal } else { nil } }
}

/// A table under construction. The parser omits empty cells, so the table fills them in afterward using row numbers and
/// the column count.
private struct ReplyTable {
    /// More cells would slow layout considerably. Even a few KB of text can describe hundreds of thousands of empty
    /// cells.
    static let limit = 4_000

    let identity: Int
    let columns: Int
    var cells: [(row: Int, column: Int, text: AttributedString)] = []

    /// Displays oversized tables as plain text, one line per row, with vertical bars between cells. Includes bars for
    /// leading empty cells and escapes bars inside cells as `\|` to make column positions clear.
    var block: ReplyBlock {
        let count = (cells.last?.row ?? 0) + 1
        guard count * columns <= Self.limit else {
            var lines: [String] = []
            var last = (row: -1, column: 0)
            for (row, column, text) in cells {
                if row != last.row {
                    lines.append("")
                    last = (row, 0)
                }
                let words = String(text.characters).replacing("|", with: "\\|")
                lines[lines.count - 1] += String(repeating: " | ", count: column - last.column) + words
                last.column = column
            }
            return .code(lines.joined(separator: "\n"))
        }
        var rows = Array(repeating: Array(repeating: AttributedString(), count: columns), count: count)
        for (row, column, text) in cells { rows[row][column] = text }
        return .table(rows)
    }
}

// A diff shared by session details and Results. Groups adjacent lines of the same kind into blocks with full-width
// backgrounds and labels positions by line number.
import SwiftUI

/// One block of a diff.
enum DiffBlock: Equatable {
    case added(String)
    case removed(String)
    case unchanged(String)
    /// A permissions change. For new or deleted files, the side without a file is `nil`.
    case mode(from: String?, to: String?)
    /// The line in the new file where the following content begins.
    case line(Int)
    /// The previous line has no trailing newline.
    case noNewline
    /// Indicates that binary content changed. No further details are available.
    case binary

    /// Groups lines by their leading symbol. Splits very long blocks into smaller sections for layout as they scroll
    /// into view.
    static func split(_ diff: some StringProtocol) -> [DiffBlock] {
        var blocks: [DiffBlock] = []
        var kind: Character = " "
        var lines: [String] = []
        func close() {
            guard !lines.isEmpty else { return }
            let text = lines.joined(separator: "\n")
            for piece in TextPieces.split(text) {
                blocks.append(kind == "+" ? .added(piece) : kind == "-" ? .removed(piece) : .unchanged(piece))
            }
            lines = []
        }
        // Swift treats the Windows line ending "\r\n" as one character. Splitting only on "\n" would miss it.
        var rest = Substring(diff).split(omittingEmptySubsequences: false) { $0 == "\n" || $0 == "\r\n" }
        if rest.last?.isEmpty == true { rest.removeLast() }
        if rest.count > 1, let from = mode(rest[0], "old mode "), let to = mode(rest[1], "new mode ") {
            blocks.append(.mode(from: from.isEmpty ? nil : from, to: to.isEmpty ? nil : to))
            rest.removeFirst(2)
        }
        for line in rest {
            if let start = start(line) {
                close()
                // Omit the position when the diff starts at the first line.
                if start > 1 { blocks.append(.line(start)) }
                continue
            }
            if line.hasPrefix("\\ ") {
                close()
                blocks.append(.noNewline)
                continue
            }
            if line == "Binary files differ" {
                close()
                blocks.append(.binary)
                continue
            }
            let sign = line.first.flatMap { "+- ".contains($0) ? $0 : nil }
            let next = sign ?? " "
            if next != kind { close() }
            kind = next
            // Leave a space after the sign so it doesn't run into a Markdown list marker ("-").
            lines.append(sign.map { "\($0) \(line.dropFirst())" } ?? String(line))
        }
        close()
        return blocks
    }

    /// Reads permissions from a line such as `old mode 0644`. Returns an empty string for the side without a file,
    /// written as `/dev/null`.
    private static func mode(_ line: Substring, _ prefix: String) -> String? {
        guard line.hasPrefix(prefix) else { return nil }
        let mode = line.dropFirst(prefix.count)
        return mode == "/dev/null" ? "" : String(mode)
    }

    /// Reads the new file's line number from `@@ -10,3 +10,5 @@`.
    private static func start(_ line: Substring) -> Int? {
        guard line.hasPrefix("@@ -"), let plus = line.firstIndex(of: "+") else { return nil }
        return Int(line[line.index(after: plus)...].prefix { $0.isNumber })
    }
}

/// A diff split into blocks. Processing a few MB can take several seconds, so this happens in the background.
struct ReadyDiff: Equatable, Sendable {
    let blocks: [DiffBlock]
    /// Whether only the beginning has been split into blocks and more remains.
    let shortened: Bool

    /// Lays out the beginning first and the whole diff on request.
    init(_ diff: String, whole: Bool = false) {
        let shown = whole ? diff[...] : Self.preview(diff)
        blocks = DiffBlock.split(shown)
        shortened = shown.endIndex < diff.endIndex
    }

    /// Stops at 400 lines or about 64 KiB. At the byte limit, use the last complete line unless that would leave less
    /// than 32 KiB of text. In that case, finish the current character.
    static func preview(_ diff: String) -> Substring {
        let limit = 64 * 1024
        let bytes = diff.utf8
        var lines = 0
        var end = bytes.startIndex
        for (offset, index) in bytes.indices.enumerated() {
            if offset == limit {
                let short = bytes.distance(from: bytes.startIndex, to: end) < limit / 2
                return diff[..<(short ? diff.wholeCharacter(from: index) : end)]
            }
            guard bytes[index] == UInt8(ascii: "\n") else { continue }
            lines += 1
            end = bytes.index(after: index)
            if lines == 400 { return diff[..<end] }
        }
        return diff[...]
    }
}

/// Lays out only the start of a diff until the user clicks "Show all". When the text changes, discards the previous
/// full diff and starts at the beginning again.
struct DiffText: View {
    let text: String
    let ready: ReadyDiff
    /// The background color of the box, distinct from its surrounding card or page.
    var fill = Color.card
    /// The diff the user asked to see in full and its fully laid-out text.
    @State private var asked: String?
    @State private var whole: (text: String, diff: ReadyDiff)?

    var body: some View {
        let shown = whole.flatMap { $0.text == text ? $0.diff : nil } ?? ready
        let blocks = shown.blocks
        ForEach(blocks.indices, id: \.self) { index in
            DiffBlockRow(block: blocks[index])
                .padding(.top, index == 0 ? Layout.tightSpacing : 0)
                .padding(.bottom, index == blocks.count - 1 ? Layout.tightSpacing : 0)
                .cardSlice(first: index == 0, last: index == blocks.count - 1, fill: fill)
        }
        if shown.shortened {
            Button("Show all") { asked = text }.textAction().disabled(asked == text).accessibilityIdentifier("diff:all")
                .task(id: asked == text ? text : nil) {
                    guard asked == text else { return }
                    let diff = await inBackground { [text] in ReadyDiff(text, whole: true) }
                    if let diff { whole = (text, diff) }
                }
        }
    }
}

/// Keeps plus and minus signs at the start of each line so differences don't rely on color alone.
private struct DiffBlockRow: View {
    let block: DiffBlock

    var body: some View {
        switch block {
        case .added(let text): lines(text, tint: .green)
        case .removed(let text): lines(text, tint: .red)
        case .unchanged(let text): lines(text, tint: nil)
        case .mode(nil, _): note(Text("New file"))
        case .mode(_, nil): note(Text("Deleted file"))
        case .mode(let from?, let to?): note(Text("Permissions changed from \(from) to \(to)"))
        case .line(let number): note(Text("Line \(number)"))
        case .noNewline: note(Text("No line break at the end of the file"))
        case .binary: note(Text("This change involves binary content, so its differences can’t be shown"))
        }
    }

    /// Shows lines of the same kind with a full-width background.
    private func lines(_ text: String, tint: Color?) -> some View {
        Text(verbatim: text)
            .font(.callout.monospaced())
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Layout.cardPadding)
            .padding(.vertical, Layout.titleGap)
            .background(tint?.opacity(Layout.tagTint) ?? .clear)
    }

    /// Uses smaller type to distinguish notes about positions, permissions, and line breaks from the body text.
    private func note(_ text: Text) -> some View {
        text.font(.caption).foregroundStyle(.supportingText)
            .padding(.horizontal, Layout.cardPadding)
            .padding(.vertical, Layout.tightSpacing)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

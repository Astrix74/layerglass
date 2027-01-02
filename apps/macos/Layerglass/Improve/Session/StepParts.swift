// The detail column shows commands, arguments, output, and the agent's text. DiffText handles diffs. Long content is
// split into small chunks built on demand so even several MB of output can scroll.
import SwiftUI

extension OpenSession {
    /// Checks the step ID and version against the index before expanding it.
    func parts(for step: SessionStep, whole: Bool) throws -> [StepPart] {
        guard let parts = try parts(step: step, whole: whole) else { throw Clipboard.ContentChanged() }
        return parts
    }

    /// Checks the message version against the index before reading the original text.
    func message(_ turn: UInt32, revision: UInt64?) throws -> StepPart {
        guard let words = try words(turn: turn, revision: revision) else { throw Clipboard.ContentChanged() }
        return words
    }
}

/// One part ready for display. Splitting and parsing run in the background so even several MB of content won't freeze
/// the window.
private struct ReadyPart: Sendable {
    enum Content: Sendable {
        case diff(ReadyDiff)
        case reply([ReplyBlock])
        /// Verbatim text split into small chunks.
        case plain([String])
        case monospaced([String])
    }

    let part: StepPart
    let content: Content

    init(_ part: StepPart, markdown: Bool = true) {
        self.part = part
        content =
            switch part.kind {
            case .diff: .diff(ReadyDiff(part.text))
            case .prose where markdown: .reply(ReplyBlock.parse(part.text))
            case .prose: .plain(TextPieces.split(part.text))
            case .command, .input, .output: .monospaced(TextPieces.split(part.text))
            }
    }

    /// Reads and prepares several parts for display.
    static func prepare(_ read: () throws -> [StepPart], markdown: Bool = true) -> Result<[ReadyPart], any Error> {
        Result { try read().map { ReadyPart($0, markdown: markdown) } }
    }
}

/// Reads content in the background when opened and displays it or explains why the read failed.
struct LoadedParts: View {
    /// Omits individual part labels when the title already identifies the content.
    var labelled = true
    /// Displays the user's own words verbatim without interpreting Markdown.
    var markdown = true
    /// Reads content from the record in the background.
    let read: @Sendable () throws -> [StepPart]
    @State private var result: Result<[ReadyPart], any Error>?

    var body: some View {
        Group {
            switch result {
            case nil: ProgressView().controlSize(.small)
            case .success(let parts): PartList(parts: parts, labelled: labelled)
            case .failure(is Clipboard.ContentChanged): Text(verbatim: Clipboard.ContentChanged.message).foregroundStyle(.supportingText)
            case .failure(let error): Text(verbatim: errorSentence(error)).foregroundStyle(.supportingText)
            }
        }
        .task {
            let ready = await inBackground { [read, markdown] in ReadyPart.prepare(read, markdown: markdown) }
            if let ready { result = ready }
        }
    }
}

/// Reads the start of each part first and the full content on request.
struct ExpandableParts: View {
    var labelled = true
    /// Reads everything when the argument is true.
    let read: @Sendable (Bool) throws -> [StepPart]
    @State private var whole = false
    /// Whether the full content is on screen. After the user clicks "Show everything", waits for the read to finish
    /// before replacing the preview.
    @State private var complete = false
    @State private var result: Result<[ReadyPart], any Error>?

    /// Keeps the preview visible while reading the full content to prevent flicker.
    var body: some View {
        Group {
            switch result {
            case nil: ProgressView().controlSize(.small)
            case .success(let parts):
                PartList(parts: parts, labelled: labelled, readWhole: complete ? nil : read) { whole = true }
                if !whole, parts.contains(where: \.part.shortened) {
                    Button("Show everything") { whole = true }
                        .textAction()
                        .accessibilityIdentifier("panel:whole")
                }
            case .failure(is Clipboard.ContentChanged): Text(verbatim: Clipboard.ContentChanged.message).foregroundStyle(.supportingText)
            case .failure(let error): Text(verbatim: errorSentence(error)).foregroundStyle(.supportingText)
            }
        }
        .task(id: whole) {
            let ready = await inBackground { [read, whole] in ReadyPart.prepare { try read(whole) } }
            if let ready { (result, complete) = (ready, whole) }
        }
    }
}

/// A sequence of content parts.
private struct PartList: View {
    @Environment(ImproveModel.self) private var model
    let parts: [ReadyPart]
    var labelled = true
    /// Reads the full text for copying when only the beginning is on screen.
    var readWhole: (@Sendable (Bool) throws -> [StepPart])?
    /// Shows as much as possible when even the full view can't fit everything so users can see which part gets copied.
    var showWhole: () -> Void = {}

    /// Explains when there's no content instead of leaving a blank space.
    var body: some View {
        if parts.isEmpty {
            Text("Nothing was recorded for this.").foregroundStyle(.supportingText)
        }
        ForEach(parts.indices, id: \.self) { index in
            let part = parts[index].part
            // For a single diff, the title already names the file.
            if labelled, parts.count > 1 || part.kind != .diff, let label = part.label {
                HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                    Text(verbatim: label)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(.supportingText)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 0)
                    if part.kind != .diff { copy(index) }
                }
                .padding(.top, Layout.rowSpacing)
            }
            // Stack chunks flush against one another without the spacing the detail column normally adds between parts.
            LazyVStack(alignment: .leading, spacing: 0) {
                switch parts[index].content {
                case .diff(let diff): DiffText(text: part.text, ready: diff)
                case .reply(let blocks): ReplyText(blocks: blocks)
                case .plain(let pieces): PlainText(pieces: pieces)
                case .monospaced(let pieces): MonospacedText(pieces: pieces)
                }
            }
            if part.kind == .prose { copy(index) }
            if part.shortened {
                Text("The rest isn’t shown.").font(.caption).foregroundStyle(.supportingText)
            }
        }
    }

    /// Copies the full text of this part. If it doesn't all fit, tells users that only the displayed portion is copied.
    private func copy(_ index: Int) -> some View {
        let part = parts[index].part
        let name = part.label ?? String(localized: "Text")
        let title =
            part.shortened && readWhole == nil ? Text("Copy the part of “\(name)” shown here") : Text("Copy \(name)")
        let session = model.session
        let source = session?.source
        let panel = session?.panel
        let revision = session?.panelRevision
        return CopyButton(
            title: title,
            isCurrent: {
                guard let session, let source else { return false }
                return model.session === session && session.source === source && session.panel == panel && session.panelRevision == revision
            }
        ) { [readWhole, showWhole] in
            guard part.shortened, let readWhole else { return part.text }
            let whole = try await Task.detached(priority: .userInitiated) { try readWhole(true) }.value
            guard whole.indices.contains(index), whole[index].kind == part.kind, whole[index].file == part.file else {
                throw Clipboard.ContentChanged()
            }
            if whole[index].shortened { showWhole() }
            return whole[index].text
        }
        .labelStyle(.iconOnly).buttonStyle(.borderless).foregroundStyle(.supportingText).help(title)
        .accessibilityIdentifier("panel:copy:\(index)")
    }
}

extension StepPart {
    /// The label above a part. Text speaks for itself and needs no extra label.
    fileprivate var label: String? {
        switch kind {
        case .prose: nil
        case .command: String(localized: "Command")
        case .input: String(localized: "Input")
        case .output: String(localized: "Output")
        case .diff: file ?? String(localized: "Changes")
        }
    }
}

/// Verbatim text split into small chunks built on demand.
private struct PlainText: View {
    let pieces: [String]

    var body: some View {
        ForEach(pieces.indices, id: \.self) { index in
            Text(verbatim: pieces[index])
                .textSelection(.enabled)
                .frame(maxWidth: Layout.readableWidth, alignment: .leading)
        }
    }
}

/// Monospaced content in a card. Chunks stack without gaps, with rounded corners only at the top and bottom.
struct MonospacedText: View {
    let pieces: [String]

    var body: some View {
        ForEach(pieces.indices, id: \.self) { index in
            Text(verbatim: pieces[index])
                .font(.callout.monospaced())
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Layout.cardPadding)
                .padding(.top, index == 0 ? Layout.cardRowPadding : 0)
                .padding(.bottom, index == pieces.count - 1 ? Layout.cardRowPadding : 0)
                .background(
                    Color.card,
                    in: UnevenRoundedRectangle(
                        topLeadingRadius: index == 0 ? Layout.cardCornerRadius : 0,
                        bottomLeadingRadius: index == pieces.count - 1 ? Layout.cardCornerRadius : 0,
                        bottomTrailingRadius: index == pieces.count - 1 ? Layout.cardCornerRadius : 0,
                        topTrailingRadius: index == 0 ? Layout.cardCornerRadius : 0))
        }
    }
}

/// Splits long text into small chunks and styles replies that show only the beginning.
enum TextPieces {
    /// Split at a newline once either target is reached. At twice the byte target, split at a character boundary even
    /// within a line.
    private static let lines = 80
    private static let bytes = 8_000

    /// Splits at line breaks and removes the newline at each split. Splits within a line if it exceeds the limit.
    /// Counting bytes takes only tens of milliseconds even for a single line several MB long.
    static func split(_ text: String) -> [String] {
        var pieces: [String] = []
        let utf8 = text.utf8
        var start = text.startIndex
        var at = start
        var lines = 0
        var bytes = 0
        while at < text.endIndex {
            let newline = utf8[at] == UInt8(ascii: "\n")
            var next = utf8.index(after: at)
            bytes += 1
            if newline { lines += 1 }
            let full = bytes >= Self.bytes * 2
            if full || newline && (lines == Self.lines || bytes >= Self.bytes) {
                if !newline { next = text.wholeCharacter(from: next) }
                let piece = text[start..<(newline ? at : next)]
                pieces.append(String(newline && piece.utf8.last == UInt8(ascii: "\r") ? piece.dropLast() : piece))
                start = next
                lines = 0
                bytes = 0
            }
            at = next
        }
        let rest = text[start...]
        pieces.append(String(rest.last?.isNewline == true ? rest.dropLast() : rest))
        return pieces.count > 1 && pieces.last == "" ? pieces.dropLast() : pieces
    }

    /// Preserves inline Markdown and whitespace. Removes links and image URLs because session records are untrusted.
    static func prose(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var styled = try? AttributedString(markdown: text, options: options) else { return AttributedString(text) }
        for run in styled.runs where run.link != nil { styled[run.range].link = nil }
        for run in styled.runs where run.imageURL != nil { styled[run.range].imageURL = nil }
        return styled
    }
}

extension String {
    /// Returns the start of the next character if `index` falls inside a character.
    func wholeCharacter(from index: Index) -> Index {
        var index = index
        while index < endIndex, Index(index, within: self) == nil { index = utf8.index(after: index) }
        return index
    }
}

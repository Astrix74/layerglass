// File text cards in the detail column. Item bodies and files referenced by commands share reading, masking, and line
// navigation. See ARCHITECTURE.md for the read interface.

import SwiftUI

/// Reads and displays file text. The header identifies the content and visible line range, with an optional "Whole
/// file" button on the right.
struct FileTextCard: View {
    /// The file metadata in the report.
    let file: FileMeta
    /// The card title. If `nil`, the card uses "Body" for the body alone or "Content" for the full text.
    var title: String? = nil
    /// Shows only the body of Markdown files.
    var bodyOnly = false
    /// The lines to highlight.
    var highlight: ClosedRange<UInt32>? = nil
    /// Whether to show the "Whole file" button. The full file view omits it.
    var wholeFileButton = true
    /// Receives the loaded revision after the text is read and split into lines. The full file view uses it to remember
    /// which revision it opened.
    var onLoad: ((FileView) -> Void)? = nil
    /// Runs after layout positions the highlighted lines so the full file view can scroll to them.
    var onMarkedPlaced: (() -> Void)? = nil
    @Environment(ConfigurationModel.self) private var model
    /// The file split into lines, or `nil` while it loads.
    @State private var loaded: LoadedText?
    /// A masked preview of the first screen, used only for full text. The preview and the full file share the same
    /// identity check.
    @State private var firstScreen: (request: ReadRequest, text: String)?
    /// The preview belongs to a specific source revision and tool. After a file switch, the previous request's first
    /// screen must stay out of the current detail view.
    private var preview: String? { firstScreen?.request == request ? firstScreen?.text : nil }
    @State private var problem: (request: ReadRequest, text: String)?

    /// The file, report version, and tool for one open request. Two tools may mark different imports in the same text.
    private struct ReadRequest: Equatable {
        /// The file ID in the report.
        let file: String
        /// The file revision in the report when the read started.
        let revision: String
        /// The tool the user opened the file from.
        let tool: ToolId?
        /// A refresh invalidates the previous snapshot's read access. Pending requests must follow report updates even
        /// if the text revision stays the same.
        let reportVersion: Int

        /// Reading and splitting lines both run in the background. Checks the current window state when the result
        /// arrives to confirm it still belongs to this request.
        @MainActor func isCurrent(in model: ConfigurationModel) -> Bool {
            model.currentTool == tool && model.index.files[file]?.revision == revision
                && reportVersion == model.reportVersion
        }
    }

    private var request: ReadRequest {
        ReadRequest(
            file: file.id, revision: file.revision, tool: model.currentTool,
            reportVersion: model.reportVersion)
    }

    /// The loaded file and its lines.
    private struct LoadedText {
        /// The file read by the core.
        let view: FileView
        /// The file revision and tool used to read the text.
        let request: ReadRequest
        /// The text split into lines.
        let lines: FileLines
    }

    /// Reuses the native text view for the same file revision to preserve the selection and reading position. Each
    /// window authorizes unmasking separately. Every refresh masks the text again.
    private var current: LoadedText? {
        guard let loaded, loaded.view.id == file.id, loaded.request.tool == request.tool,
            loaded.request.revision == file.revision || loaded.view.revision == file.revision
        else { return nil }
        return loaded
    }

    /// Chooses paged reading or annotated text based on the source state. Shows the first screen or an error during
    /// loading.
    var body: some View {
        // Read credentials and files on disk that exceed the read limit in sections. Only ordinary configuration files
        // use the full text view with syntax highlighting.
        if file.readsInSections, let snapshot = model.snapshot {
            FilePageView(file: file.id, snapshot: snapshot, showPath: false)
        } else if file.state != .text {
            Card {
                CardRow {
                    VStack(alignment: .leading, spacing: Layout.titleGap) {
                        Text(verbatim: file.unopenedReason)
                        sourceNote
                    }
                    .foregroundStyle(.supportingText)
                }
            }
        } else {
            Card {
                header
            } content: {
                CardRow {
                    if let current {
                        FileTextView(
                            view: current.view, lines: current.lines, file: file, from: from(current.lines),
                            highlight: highlight, onMarkedPlaced: onMarkedPlaced, preview: preview)
                    } else if let problem, problem.request == request {
                        Text(verbatim: problem.text)
                            .foregroundStyle(.orange)
                    } else {
                        FileTextPreview(text: preview)
                    }
                }
            }
            // Reread when switching tools so each tool's page shows its own import markers for a shared file.
            .task(id: request) { [request] in
                guard let snapshot = model.snapshot else { return }
                // Reuse ordinary text already loaded for this revision. Markdown requires another check of import
                // targets.
                if file.lang != .markdown, let current, current.view.revision == request.revision { return }
                do {
                    let preview: @MainActor @Sendable (String) throws -> Void = { text in
                        guard request.isCurrent(in: model) else { throw CancellationError() }
                        firstScreen = (request, text)
                    }
                    let previous = current.map { (view: $0.view, lines: $0.lines) }
                    let (view, lines) = try await model.readFile(
                        request.file, tool: request.tool, snapshot: snapshot, previous: previous,
                        onPreview: !bodyOnly && previous == nil ? preview : nil)
                    guard !Task.isCancelled, request.isCurrent(in: model) else { return }
                    loaded = LoadedText(view: view, request: request, lines: lines)
                    problem = nil
                    onLoad?(view)
                } catch {
                    guard !Task.isCancelled, request.isCurrent(in: model) else { return }
                    // Discard old text on read failure because it no longer reflects the file on disk.
                    loaded = nil
                    problem = (request, errorSentence(error))
                }
            }
        }
    }

    /// The card header shows the title and visible line range, with "Whole file" on the right.
    private var header: some View {
        VStack(alignment: .leading, spacing: Layout.titleGap) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                Text(verbatim: title ?? (startsLater ? String(localized: "Body") : String(localized: "Content")))
                    .font(.headline)
                if let current {
                    Text(verbatim: range(current.lines))
                        .font(.subheadline)
                        .foregroundStyle(.supportingText)
                }
                Spacer()
                if wholeFileButton {
                    Button {
                        model.openFile(file.id, after: true)
                    } label: {
                        Label("Whole file", systemImage: "arrow.up.left.and.arrow.down.right")
                    }
                    .buttonStyle(.bordered)
                    .revealedByFocus()
                }
            }
            sourceNote
        }
    }

    /// The note immediately after the content title explains decoded line numbers and shows whether system preferences
    /// are enforced.
    @ViewBuilder private var sourceNote: some View {
        if let note = file.origin.contentNote(readable: file.state == .text) {
            Text(verbatim: note)
                .font(.callout)
                .foregroundStyle(.supportingText)
        }
    }

    /// The first line to display. A Markdown body starts after the front matter when shown alone. Everything else
    /// starts at line 1.
    private func from(_ lines: FileLines) -> UInt32 {
        bodyOnly && file.lang == .markdown ? lines.bodyStart() : 1
    }

    /// Whether the displayed text starts after line 1.
    private var startsLater: Bool {
        guard let current else { return false }
        return from(current.lines) > 1
    }

    /// A count like "12 lines" or a body range like "Lines 6–10".
    private func range(_ lines: FileLines) -> String {
        let total = UInt32(lines.lines.count)
        let start = from(lines)
        if start <= 1 { return String(localized: "\(Int(total)) lines") }
        return start == total ? String(localized: "Line \(start)") : String(localized: "Lines \(start)–\(total)")
    }
}

/// Previews the first plain text file referenced by a hook, MCP, or status line command in the detail view. The
/// reference must be an execution target or argument that Layerglass found and registered.
struct RunFileCard: View {
    /// The resources the item uses.
    let uses: [Use]
    @Environment(ConfigurationModel.self) private var model

    /// Identifies command and argument files among registered references and passes eligible files to the text preview.
    var body: some View {
        let reference = uses.first { reference in
            guard reference.how == .run || reference.how == .argument,
                reference.state == .found, let id = reference.file
            else { return false }
            return model.index.files[id]?.state == .text
        }
        if let reference, let id = reference.file, let file = model.index.files[id] {
            let title =
                reference.how == .run
                ? String(localized: "Executable referenced by the command")
                : String(localized: "File passed as a command argument")
            FileTextCard(file: file, title: title)
        }
    }
}

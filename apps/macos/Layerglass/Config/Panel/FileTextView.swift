// Shows line numbers on the left, source text with secrets masked and syntax highlighting from the core in the middle,
// and key descriptions at line ends. Users can select and copy the entire text. Only clicking a masked value reveals
// it. Clicking again masks it. Imports and links open their target files in the detail column. Clicking a line-end
// description opens its item. A background color highlights marked lines. Text always uses the native text view
// (`FileTextArea`) and never a web view (see "Interface" in docs/security-model.md). Revealed values stay in this view
// alone and are discarded whenever the file revision changes.

import SwiftUI

/// Displays file text. Requires an enclosing scroll view.
struct FileTextView: View {
    /// The file read by the core, including masked text, markers, syntax highlighting, and revision.
    let view: FileView
    /// The file split into lines once in the background at read time. Rendering reuses those lines.
    let lines: FileLines
    /// The report's file metadata. The file type determines where to look up descriptions at line ends.
    let file: FileMeta
    /// The first line to display. Markdown bodies start after the front matter.
    var from: UInt32 = 1
    /// The lines to highlight, or `nil` for no highlighting.
    var highlight: ClosedRange<UInt32>? = nil
    /// Runs when layout positions the highlighted lines and again when they move, for example after a change in the
    /// detail column's width reflows the text. The full file view then decides whether to scroll to them.
    var onMarkedPlaced: (() -> Void)? = nil
    /// The masked first screen from the same file revision. The full set of markers is prepared in the background.
    var preview: String? = nil
    @Environment(ConfigurationModel.self) private var model
    /// Values the user revealed, keyed by file, revision, and index. They stay in this view alone and are discarded on
    /// revision changes.
    @State private var revealed: [String: String] = [:]
    /// Different markers can reveal values concurrently. Only the last click on a given marker counts.
    @State private var pending: [String: Task<Void, Never>] = [:]
    /// The file and revision on display. Revealing a value requires a response from the core. If the revision changes
    /// before it arrives, the view discards the value.
    @State private var showing = ""
    @State private var problem: String?
    /// The rectangle the highlighted lines occupy in the text area, or `nil` before layout or when nothing is
    /// highlighted.
    @State private var markedRect: CGRect?

    @State private var prepared: Prepared?
    /// The fully masked content. Hiding a value or revoking permission restores it immediately without waiting for
    /// background preparation.
    @State private var masked: Prepared?
    /// The user's reading position. When switching files or jumping to another diagnostic, the new source line takes
    /// precedence.
    @State private var reading: Reading?
    /// All source text shares one immutable set of fonts and colors.
    private static let palette = FileTextContent.Palette()

    /// Shows a masked first screen while the full rich text is prepared in the background. Passes the current section
    /// to TextKit once sections are ready. Always checks source links against the current annotations.
    var body: some View {
        let requested = contentKey
        VStack(alignment: .leading, spacing: 0) {
            if let problem {
                Text(verbatim: problem)
                    .font(.callout)
                    .foregroundStyle(.orange)
                    .padding(.bottom, Layout.rowSpacing)
            }
            if let prepared = shown(for: requested) {
                // Reuse the text view when annotations change or a value is revealed or masked to preserve the reading
                // position and keyboard focus. After markers change, block actions on old indices until new content
                // arrives.
                let sections = prepared.sections
                let active = sectionIndex(in: sections)
                if sections.ranges.count > 1 {
                    FileSectionNavigation(index: active, count: sections.ranges.count) {
                        reading = Reading(file: view.id, highlight: highlight, section: $0)
                    }
                }
                FileTextArea(
                    key: prepared.key.onSection(active), content: { sections.content(at: active) },
                    fullText: sections.ranges.count > 1 ? sections.whole.text : nil,
                    onMark: { if prepared.key.hasSameMarks(as: requested) { follow($0, in: active, showing: prepared.key.revealed) } },
                    onItem: { if prepared.key == requested { model.openItem($0, after: true) } },
                    onMarked: { if prepared.key == requested { markedRect = $0 } }
                )
                .overlay(alignment: .top) { if prepared.key == requested { marker } }
            } else {
                FileTextPreview(text: preview)
            }
        }
        .task(id: requested) {
            if prepared?.key.canStand(for: requested) != true { prepared = nil }
            if masked?.key.canStand(for: requested) != true { masked = nil }
            // Include only values this request allows. Leave values revealed in the meantime for the next request.
            let values = visibleValues.filter { requested.revealed.contains($0.key) }
            let palette = Self.palette
            let asked = permission
            let worker = Task.detached(priority: .userInitiated) { [view, lines] in
                let content = FileTextContent.make(
                    view: view, lines: lines, role: requested.role, tool: requested.tool, from: requested.from,
                    highlight: requested.highlight, palette: palette, diagnostics: requested.diagnostics,
                    onPage: { requested.destinations.contains($0) },
                    revealed: { values["\(view.id)|\(view.revision)|\($0)"] })
                return FileTextSections(content)
            }
            let result = await withTaskCancellationHandler {
                await worker.value
            } onCancel: {
                worker.cancel()
            }
            guard !Task.isCancelled, values.isEmpty || asked == permission else { return }
            let next = Prepared(key: requested, sections: result)
            prepared = next
            if requested.revealed.isEmpty { masked = next }
        }
        // Discard all revealed values when the file or revision changes. They belong to the revision that's no longer
        // on display.
        .onDisappear { cancelDisclosures() }
        .onChange(of: permission, initial: true) {
            cancelDisclosures()
            showing = permission
            revealed = [:]
            problem = nil
        }
    }

    /// Prefers the latest prepared content unless it reveals a value that should now be hidden. In that case, shows the
    /// fully masked copy.
    private func shown(for requested: FileTextArea.ContentKey) -> Prepared? {
        [prepared, masked].lazy.compactMap { $0 }.first { $0.key.canStand(for: requested) }
    }

    /// Keeps the current page when refreshing the same file. Jumps from search or diagnostics open the corresponding
    /// line directly. When revealing or masking a value changes section boundaries, follows that value.
    private func sectionIndex(in sections: FileTextSections) -> Int {
        guard let reading, reading.file == view.id, reading.highlight == highlight else {
            return sections.index(for: highlight?.lowerBound)
        }
        if let mark = reading.mark, mark.version == version, let section = sections.index(ofMark: mark.index) { return section }
        return min(reading.section, sections.ranges.count - 1)
    }

    /// An invisible overlay on the highlighted lines. The enclosing scroll view scrolls to its ID, the first
    /// highlighted line number. VoiceOver and UI tests also use it to locate the lines. A separate spacer sits above
    /// the overlay because top padding would become part of the scroll target and make the view stop halfway.
    @ViewBuilder private var marker: some View {
        if let rect = markedRect, let first = highlight?.lowerBound, let last = highlight?.upperBound {
            VStack(spacing: 0) {
                Color.clear
                    .frame(height: rect.minY)
                Color.clear
                    .frame(height: rect.height)
                    .accessibilityElement()
                    .accessibilityLabel(Text("Lines \(first)–\(last)"))
                    .accessibilityIdentifier("file:marked")
                    .id(first)
                    // The scroll target must appear before it's usable. Notify the parent then and again whenever its
                    // position changes.
                    .task(id: rect) { onMarkedPlaced?() }
            }
            .allowsHitTesting(false)
        }
    }

    /// Rejects late results and discards layouts containing unmasked values when the detail view closes or permission
    /// is revoked.
    private func cancelDisclosures() {
        for task in pending.values { task.cancel() }
        pending.removeAll()
        revealed.removeAll()
        if prepared?.key.revealed.isEmpty == false { prepared = nil }
    }

    /// The displayed file and revision in the form "file|revision".
    private var version: String {
        "\(view.id)|\(view.revision)"
    }

    /// Masked text can retain the reading position. The first redraw immediately invalidates the old permission.
    private var permission: String { "\(model.disclosure)|\(version)" }

    /// Passes only values still authorized for display to the text layout task.
    private var visibleValues: [String: String] { showing == permission ? revealed : [:] }

    /// The text and annotation values that affect layout and clicks. Identifies which annotation changed targets even
    /// when the page has the same number of items.
    private var contentKey: FileTextArea.ContentKey {
        let items = model.index.items
        let destinations = lines.destinations.filter { items[$0] != nil }
        return .init(
            version: version, role: file.role, tool: model.currentTool, from: from, highlight: highlight,
            marks: view.marks, destinations: destinations, revealed: Set(visibleValues.keys), diagnostics: diagnosticLines)
    }

    /// Diagnostics for the current text revision. Fixing a reference target can leave the text unchanged, but line-end
    /// descriptions still need to update with the report.
    private var diagnosticLines: [UInt32: [LineLabel]] {
        guard view.revision == file.revision else { return [:] }
        let issues = model.currentDiagnostics.files[file.id, default: []]
        var labels: [UInt32: [LineLabel]] = [:]
        for issue in issues {
            let item = issue.source.item.flatMap { model.index.items[$0] == nil ? nil : $0 }
            for line in issue.lines(in: file.id) {
                labels[line, default: []].append(
                    LineLabel(name: nil, text: issue.lineNote, item: item, diagnostic: issue.state))
            }
        }
        return labels
    }

    /// Keys each revealed value by file, revision, and index.
    private func key(_ secret: UInt32) -> String {
        "\(view.id)|\(view.revision)|\(secret)"
    }

    /// Handles a click on the marker at `index` in `view.marks`. Toggles masking for a secret or follows an import or
    /// link to its file or item in the detail column. `section` is the marker's current section, and `showing` contains
    /// the values currently visible.
    private func follow(_ index: Int, in section: Int, showing displayed: Set<String>) {
        guard view.marks.indices.contains(index) else { return }
        let mark = view.marks[index]
        switch mark.kind {
        case .secret:
            guard let secret = mark.secret else { return }
            reading = Reading(file: view.id, highlight: highlight, section: section, mark: (index, version))
            let key = key(secret)
            // Masking another value briefly hides this one too. It's about to reappear, and clicking it means the user
            // wants to see it.
            if revealed[key] != nil, !displayed.contains(key) { return }
            pending.removeValue(forKey: key)?.cancel()
            if revealed[key] != nil {
                revealed[key] = nil
                return
            }
            // Preserving the selection doesn't require retaining the original scan. Get the current registry only on
            // click. The core rechecks the revision on disk and the secret ID.
            guard let snapshot = model.snapshot, model.index.files[view.id]?.revision == view.revision else { return }
            let asked = permission
            pending[key] = Task {
                do {
                    let value = try await model.revealSecret(
                        file: view.id, index: secret, revision: view.revision, snapshot: snapshot)
                    // Discard the value if the revision changed while we waited.
                    guard !Task.isCancelled, asked == showing, asked == permission, model.index.files[view.id]?.revision == view.revision
                    else { return }
                    revealed[key] = value
                    problem = nil
                } catch {
                    // If the revision changed while we waited, discard the message about the previous revision.
                    guard !Task.isCancelled, asked == showing, asked == permission, model.index.files[view.id]?.revision == view.revision
                    else { return }
                    problem = errorSentence(error)
                }
            }
        case .import, .link:
            // Open the item if it's on this page. If it belongs to another setup or project, open its file.
            if let item = mark.item, model.index.items[item] != nil {
                model.openItem(item, after: true)
            } else if let file = mark.file {
                model.openFile(file, after: true)
            }
        case .folder, .missing, .error, .key, .defines:
            break
        }
    }
}

/// Content prepared in the background.
private struct Prepared {
    /// The inputs used to prepare the content.
    let key: FileTextArea.ContentKey
    /// The text split into sections.
    let sections: FileTextSections
}

/// The user's reading position in a long file.
private struct Reading {
    /// The file being read.
    let file: String
    /// The lines highlighted at that point.
    let highlight: ClosedRange<UInt32>?
    /// The section index.
    let section: Int
    /// The marker index and file revision of the last value the user revealed or masked.
    var mark: (index: Int, version: String)?
}

/// Shows the masked first screen the core extracts from this revision's full syntax tree while TextKit content is being
/// prepared.
struct FileTextPreview: View {
    /// The masked first screen from the core, empty during the read and displayed until the full layout is ready.
    let text: String?
    /// Shows read progress while waiting and a monospaced preview once the first screen arrives.
    var body: some View {
        if let text {
            Text(verbatim: text).font(.system(.callout, design: .monospaced))
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier("file:preview")
        } else {
            // Annotations and the first screen arrive separately. Use one status VoiceOver can read to avoid briefly
            // adding and removing the system spinner twice.
            Label("Reading the configuration…", systemImage: "doc.text.magnifyingglass")
                .font(.callout)
                .foregroundStyle(.supportingText)
                .appearsLate()
        }
    }
}

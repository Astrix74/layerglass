// The full file page in the detail column shows the source, format errors, and references. It scrolls to the selected
// lines on open and after width changes.

import SwiftUI

/// Shows the file's name, path, line count, number of masked secrets, and what uses it, followed by the full text.
/// Opening a "line N" link highlights those lines and scrolls to them. For malformed files, reports the error line
/// first and still shows the full text with that location highlighted.
struct FileDetailView: View {
    /// The file ID.
    let fileID: String
    /// The lines to highlight.
    let lines: ClosedRange<UInt32>?
    /// The file revision the requested lines belong to. Old line numbers don't carry over when the file changes.
    let expectedRevision: String?
    /// A member of a directory the user expanded. Its path stays in the core.
    var resource: ResourceFile? = nil
    @Environment(ConfigurationModel.self) private var model
    /// The revision of the text on the card, or `nil` until it loads.
    @State private var showing: String?
    /// Whether to scroll to the requested lines. Scrolls once on open and returns to those lines after text reflows
    /// when the detail column expands or returns to its original width.
    @State private var toMarked = ScrollToMarked.onOpen
    /// Whether the user has scrolled manually. After that, expanding or restoring the detail column preserves the
    /// user's position instead of returning to the requested lines.
    let userScrolled: Bool
    /// The detail page's proxy scrolls to source lines so the file content needs no separate scroll view.
    let scrollTo: (UInt32) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Resolves the file ID to a source in the current snapshot and organizes errors, usage, text, and line navigation.
    var body: some View {
        if let file = model.index.files[fileID] {
            VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                DetailTitle(name: file.name, note: facts(file))
                let usedBy = model.usedBy[fileID] ?? []
                // Omit the card when there's nothing to show.
                if file.linkTo != nil || !usedBy.isEmpty || !model.sharedWith(fileID).isEmpty {
                    FactsCard {
                        if file.linkTo != nil {
                            FactRow(label: String(localized: "Location")) {
                                PlaceText(path: file.path, linkTo: file.linkTo)
                            }
                        }
                        UsedByFacts(ids: [fileID])
                        SharedFacts(ids: [fileID])
                    }
                }
                let diagnostics = model.currentDiagnostics.files[file.id, default: []]
                if !diagnostics.isEmpty {
                    Card {
                        CardRow {
                            DiagnosticNotes(diagnostics: diagnostics, openedFile: file.id, detailed: true)
                        }
                    }
                }
                FileTextCard(
                    file: file, title: String(localized: "Content"), highlight: marked(file, revision: showing),
                    wholeFileButton: false,
                    onLoad: { view in
                        showing = view.revision
                    },
                    onMarkedPlaced: {
                        // Preserve the user's scroll position when reloading a changed file or resizing the window.
                        guard !userScrolled, toMarked != .no, let first = marked(file, revision: showing)?.lowerBound else { return }
                        if toMarked == .onOpen {
                            Motion.moving(reduce: reduceMotion) { scrollTo(first) }
                        } else {
                            // Jump straight to the lines after reflow. The detail column is already widening, so avoid
                            // animating the scroll too.
                            scrollTo(first)
                        }
                        toMarked = .no
                    })
            }
            .padding(Layout.panelPadding)
            // Once the user scrolls, don't pull them back when highlights arrive late or the column expands.
            .onChange(of: model.panel.filled) { toMarked = userScrolled ? .no : .afterRefit }
            .onChange(of: userScrolled) { if userScrolled { toMarked = .no } }
        } else if let resource, let snapshot = model.snapshot {
            // A directory member may lack its own report file ID. Locate it again in the current snapshot using the
            // registered resource reference.
            FilePageView(file: fileID, snapshot: snapshot, showPath: true, resource: resource)
                .padding(Layout.panelPadding)
        } else {
            Text("This file is no longer there")
                .foregroundStyle(.supportingText)
                .padding(Layout.panelPadding)
        }
    }

    /// Shows the path and masked secret count below the name. For symbolic links, the "Location" row below already
    /// pairs the path with its target. The card below shows the line count in its header. Omits both duplicates and
    /// returns `nil` when neither path nor secret count remains, leaving no blank line.
    private func facts(_ file: FileMeta) -> String? {
        var parts = file.linkTo == nil ? [file.path] : []
        if file.secrets > 0 { parts.append(String(localized: "\(Int(file.secrets)) secrets masked")) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// Highlights requested lines only in the matching file revision. Checks format errors against the report revision
    /// too and waits for the read before highlighting.
    func marked(_ file: FileMeta, revision: String?) -> ClosedRange<UInt32>? {
        guard let revision else { return nil }
        if expectedRevision == revision, let lines { return lines }
        guard file.revision == revision else { return nil }
        guard let error = file.error, error.code != .tooDeep, error.code != .yamlAliasLimit else { return nil }
        return error.line...error.line
    }
}

/// Whether and when the full file view scrolls to highlighted lines.
private enum ScrollToMarked {
    /// On open, scrolls to the lines once layout positions them.
    case onOpen
    /// After the detail column expands or returns to its original width, waits for text to reflow and returns to the
    /// lines.
    case afterRefit
    /// Leaves the view where the user scrolled.
    case no
}

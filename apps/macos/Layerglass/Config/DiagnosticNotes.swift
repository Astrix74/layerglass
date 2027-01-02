// Places diagnostics in the existing list, file or item detail using the same source and line navigation.

import SwiftUI

/// Gives the status icon its own column as wide as an item row's icon so all lines to the right start at the same
/// position.
private struct DiagnosticLine<Content: View>: View {
    let state: DiagnosticState
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Image(systemName: state.symbol).foregroundStyle(state.tint)
                .frame(width: Layout.sidebarBadgeSize)
                .accessibilityHidden(true)
            content
        }
        .font(.callout)
    }
}

/// A one-sentence diagnostic explanation for item rows and the file tree.
struct DiagnosticCaption: View {
    /// The reason to show first in this row.
    let diagnostic: ConfigurationDiagnostic

    /// Chooses an icon from the diagnostic state and shows the reason supplied by the rules.
    var body: some View {
        DiagnosticLine(state: diagnostic.state) { Text(verbatim: diagnostic.summary).lineLimit(2) }
    }
}

/// A group of inline notices. Item and source details explain the impact and how to address it. Kind cards can show
/// just the source.
struct DiagnosticNotes: View {
    /// Results already filtered to the current configuration scope.
    let diagnostics: [ConfigurationDiagnostic]
    /// The source file currently on display. When the user is already in this file, keeps only location links and other
    /// sources.
    var openedFile: String? = nil
    /// The current kind. For dependencies on another kind, explains only the impact and links back to the original
    /// file.
    var category: KindId? = nil
    /// Adds remedies and related locations in the detail view.
    var detailed = false
    @Environment(ConfigurationModel.self) private var model

    /// Shows the diagnostic in the kind where the problem originates and marks loading status as unknown for other
    /// affected kinds. Opening the full explanation reveals related sources.
    var body: some View {
        ForEach(diagnostics, id: \.id) { diagnostic in
            let secondary = category.map { $0 != diagnostic.kind } ?? false
            DiagnosticLine(state: secondary ? .unknown : diagnostic.state) {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    if secondary {
                        Text("What loads from this file is unknown").foregroundStyle(.supportingText)
                    } else {
                        Text(verbatim: diagnostic.summary).lineLimit(2)
                        if detailed {
                            Text(verbatim: diagnostic.impact)
                            Text(verbatim: diagnostic.repair)
                        }
                    }
                    if let file = model.index.files[diagnostic.source.file] {
                        if openedFile == nil, category != nil || detailed {
                            Text(verbatim: file.path)
                                .foregroundStyle(.supportingText)
                                .lineLimit(2)
                                .truncationMode(.middle)
                        }
                        if file.id != openedFile {
                            sourceButton(diagnostic.source, name: category == nil ? "Open file" : "Show where")
                        } else if diagnostic.source.lines != nil, !diagnostic.isSyntaxError {
                            // Opening the file already highlights the line with the syntax error.
                            sourceButton(diagnostic.source, name: "Show where")
                        }
                    }
                    if detailed {
                        ForEach(Array(diagnostic.related.enumerated()), id: \.offset) { _, source in
                            if let file = model.index.files[source.file] {
                                sourceButton(source, name: "Open related source: \(file.path)")
                            }
                        }
                    }
                }
            }
        }
    }

    /// The ID and line number come from the current report. The existing file opener checks the version and handles
    /// refreshes.
    private func sourceButton(_ source: DiagnosticSource, name: LocalizedStringKey) -> some View {
        Button(name) {
            model.openFile(source.file, lines: source.lines.map { $0.from...$0.to }, after: detailed)
        }
        .buttonStyle(.bordered)
        .revealedByFocus()
        .accessibilityIdentifier("diagnostic:source")
    }
}

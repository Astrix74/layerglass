// Renders directories from the background index for the selected setup or project. Selecting a file still retrieves its
// contents by ID from the current snapshot.
import SwiftUI

/// Handles only expanding directories and selecting files.
struct AllFilesView: View {
    /// The heading and documentation link refer to the same tool as this group of sources.
    let tool: ToolId
    /// The background query for the current scope has already grouped paths and applied the system sort order.
    let folders: [TopFolder]
    /// Diagnostics for the tool that owns the sources page. Switching tools must never reuse another tool's check
    /// results.
    let diagnostics: DiagnosticIndex

    /// Preserves expansion state when the user leaves This Mac and stops observing detail selection and refresh
    /// notifications.
    var visible = true

    var body: some View {
        AllFilesHeaderView(tool: tool)
        ForEach(folders, id: \.path) { top in
            FolderCard(tool: tool, top: top, diagnostics: diagnostics, visible: visible)
        }
    }
}

/// Shows a group's folder path and file count above the card and its folder tree inside the card.
private struct FolderCard: View {
    /// Kind labels use this tool's terminology.
    let tool: ToolId
    /// The group this card displays.
    let top: TopFolder
    /// File IDs and diagnostics come from the same scope.
    let diagnostics: DiagnosticIndex
    /// Only the foreground file tree needs to track item selection and refresh highlights.
    let visible: Bool
    /// Tracks toggled folders by their paths in the tree. Other folders keep the default, which expands folders with
    /// few files.
    @State private var toggled: Set<String> = []
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Shows one group of configuration sources and inserts child rows according to the current expansion state.
    var body: some View {
        Card {
            HStack {
                Text(verbatim: top.path)
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Text(top.tree.count, format: .number)
                    .font(.subheadline.monospacedDigit())
                    .foregroundStyle(.supportingText)
            }
        } content: {
            ForEach(rows, id: \.key) { row in
                Group {
                    switch row.kind {
                    case .folder(let folder):
                        FolderLine(folder: folder, open: isOpen(row.key, folder), depth: row.depth) {
                            Motion.moving(reduce: reduceMotion) {
                                if toggled.contains(row.key) { toggled.remove(row.key) } else { toggled.insert(row.key) }
                            }
                        }
                    case .file(let file):
                        FileLine(
                            tool: tool, file: file, diagnostic: diagnostics.first(diagnostics.files[file.meta.id]),
                            depth: row.depth, visible: visible)
                    }
                }
                // Fade new rows in once there's room for them. On collapse, fade them out first.
                .transition(Motion.rowInOut)
            }
        }
    }

    /// One visible row in the tree.
    private struct Row {
        /// The path in the tree serves as the ID.
        let key: String
        /// The nesting depth.
        let depth: Int
        /// Whether the row represents a folder or a file.
        let kind: Kind

        /// The types of entries a row can represent.
        enum Kind {
            case folder(FolderNode)
            case file(ListedFile)
        }
    }

    /// Whether a folder is expanded. Folders with few files start expanded. Clicking toggles the state.
    private func isOpen(_ key: String, _ folder: FolderNode) -> Bool {
        (folder.count <= Layout.openFilesUpTo) != toggled.contains(key)
    }

    /// Flattens the tree into visible rows with folders before files. Omits everything inside collapsed folders.
    private var rows: [Row] {
        var rows: [Row] = []
        func walk(_ node: FolderNode, path: String, depth: Int) {
            for folder in node.folders {
                let key = "\(path)/\(folder.name)"
                rows.append(Row(key: key, depth: depth, kind: .folder(folder)))
                if isOpen(key, folder) { walk(folder, path: key, depth: depth + 1) }
            }
            for file in node.files {
                rows.append(Row(key: file.meta.id, depth: depth, kind: .file(file)))
            }
        }
        walk(top.tree, path: top.path, depth: 0)
        return rows
    }
}

/// A folder row shows a downward arrow when expanded and a file count when collapsed.
private struct FolderLine: View {
    /// The folder this row represents.
    let folder: FolderNode
    /// Whether the folder is expanded.
    let open: Bool
    /// The nesting depth.
    let depth: Int
    /// Toggles expansion on click.
    let toggle: () -> Void

    /// Clicking the folder row toggles expansion without moving the folder in the tree.
    var body: some View {
        Button(action: toggle) {
            CardRow {
                HStack(spacing: Layout.tightSpacing) {
                    Image(systemName: open ? "chevron.down" : "chevron.right")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(width: Layout.disclosureWidth)
                    Label {
                        Text(verbatim: folder.name).accessibilityLabel(Text("Folder \(folder.name)"))
                    } icon: {
                        Image(systemName: "folder")
                    }
                    Spacer()
                    if !open {
                        Text("\(folder.count) files")
                            .foregroundStyle(.supportingText)
                    }
                }
                .padding(.leading, CGFloat(depth) * Layout.importIndent)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .clickableRow()
        // Only the arrow direction shows the expansion state visually. Describe it in words for VoiceOver.
        .accessibilityValue(open ? Text("Expanded") : Text("Collapsed"))
    }
}

/// A file row shows the name, kinds and whether the file takes effect. The right side shows the line count or why the
/// file can't open. Clicking opens it in the detail column.
private struct FileLine: View {
    /// Kind labels use this tool's terminology.
    let tool: ToolId
    /// The file this row represents.
    let file: ListedFile
    /// The diagnostic to show first for this source.
    let diagnostic: ConfigurationDiagnostic?
    /// The nesting depth.
    let depth: Int
    /// A hidden source tree keeps only its structure and reads the latest selection when it returns to the foreground.
    let visible: Bool
    @Environment(ConfigurationModel.self) private var model

    /// Clicking a registered file passes its ID to the window's detail navigation.
    var body: some View {
        Button {
            model.openFile(file.meta.id)
        } label: {
            CardRow {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    HStack(spacing: Layout.rowSpacing) {
                        Label {
                            Text(verbatim: file.name)
                        } icon: {
                            Image(systemName: "doc").foregroundStyle(.secondary)
                        }
                        Spacer()
                        if file.setup.idle {
                            TagView(tag: RowTag(text: String(localized: "No effect"), style: .warn))
                        }
                        ForEach(tags, id: \.self) { tag in
                            TagView(tag: RowTag(text: tag))
                        }
                        Text(verbatim: size)
                            .foregroundStyle(.supportingText)
                            .monospacedDigit()
                    }
                    if let diagnostic { DiagnosticCaption(diagnostic: diagnostic) }
                }
                .padding(.leading, CGFloat(depth) * Layout.importIndent + Layout.fileIndent)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .clickableRow(selected: isOpen)
        // Flash briefly when the file changes.
        .flashing(visible && model.changes.flashed.contains(file.meta.id))
        .accessibilityIdentifier("file:\(file.name)")
    }

    /// The tags on the right show the file's kinds. Files referenced only by Markdown links from other files, such as
    /// documents in a project's `docs/`, aren't configuration files themselves. The core marks them as `linked`, so the
    /// tag reads "Linked" in place of a kind name. Opening the file shows what links to it in the detail column.
    private var tags: [String] {
        file.setup.linked ? [String(localized: "Linked")] : file.setup.kinds.map(tool.name(for:))
    }

    private var isOpen: Bool {
        visible && model.panel.current == .file(file.meta.id, lines: nil)
    }

    /// Shows a text file's line count on the right. For other files, shows the size or explains why the file can't be
    /// opened. Files whose contents are read only when opened have no line count yet, so they also show the size.
    private var size: String {
        let counted = file.meta.state == .text && (file.meta.lines > 0 || file.meta.bytes == 0)
        return counted ? String(localized: "\(Int(file.meta.lines)) lines") : file.meta.unopenedNote
    }
}

// One level the user expanded in the resource tree. Pass only directory or file IDs from this snapshot to the core.
// Explain symbolic link cycles where they occur.

import SwiftUI

/// Shows one directory. Checks the relevant members only on entering a subdirectory or changing pages. Disk reads stay
/// off the main thread.
struct FolderDirectoryView: View {
    /// The snapshot that registered these IDs.
    let snapshot: Snapshot
    /// The current directory ID.
    let id: String
    /// Names from the directory root to this level. They determine the default expansion state and never go to Rust.
    let path: [String]
    /// Registered information for a small directory. Files containing definitions link to their items.
    let tree: Folder
    /// The current detail entry owns the expansion state, which can be released when the user navigates back out of it.
    let owner: PanelEntry
    /// State to preserve during navigation and on return from another detail view.
    @Environment(ConfigurationModel.self) private var model
    @State private var rows: [DirectoryRow] = []
    /// The request's starting position and the latest continuation position returned.
    @State private var offset: UInt64 = 0
    /// The starting position for the next batch of directory members, empty at the end.
    @State private var next: UInt64?
    @State private var loaded: UInt64?
    @State private var problem: String?
    /// Tracks subdirectories the user expanded (true) or collapsed (false) by `DirectoryRow.place`. Others follow
    /// `openByDefault`.
    @State private var chosen: [String: Bool] = [:]

    /// Shows one row per loaded directory member and requests resources as the user expands folders, changes pages, or
    /// opens items.
    var body: some View {
        LazyVStack(alignment: .leading, spacing: Layout.tightSpacing) {
            ForEach(rows, id: \.id) { row in
                member(row)
            }
            if let problem {
                Text(verbatim: problem).font(.caption).foregroundStyle(.supportingText)
            } else if loaded != offset {
                // Small trees expand several levels at once. Show only read status at each level to avoid repeatedly
                // attaching spinner observers to short-lived rows.
                Text("Reading folder…").font(.caption).foregroundStyle(.supportingText).appearsLate()
            } else if let next {
                Button("Show more files") { offset = next }.revealedByFocus()
            } else if rows.isEmpty {
                Text("Empty folder").font(.caption).foregroundStyle(.supportingText)
            }
        }
        .onAppear { chosen = model.panelMemory.folders[owner] ?? [:] }
        .task(id: offset) {
            let requested = offset
            do {
                let result = try await Task.detached(priority: .userInitiated) {
                    try snapshot.directoryPage(id: id, offset: requested)
                }.value
                guard !Task.isCancelled, model.snapshot === snapshot, loaded != requested else { return }
                rows.append(contentsOf: result.rows)
                next = result.next
                loaded = requested
                problem = nil
            } catch {
                guard !Task.isCancelled, model.snapshot === snapshot else { return }
                problem = errorSentence(error)
            }
        }
    }

    /// A directory member. Links outside this root, cycles, and unreadable members each get their own rows.
    @ViewBuilder private func member(_ row: DirectoryRow) -> some View {
        switch row.kind {
        case .folder:
            let child = path + [row.name]
            let isOpen = chosen[row.place] ?? openByDefault(child)
            Button {
                model.panelMemory.folders[owner, default: [:]][row.place] = !isOpen
                chosen[row.place] = !isOpen
            } label: {
                HStack(spacing: Layout.tightSpacing) {
                    Image(systemName: isOpen ? "chevron.down" : "chevron.right")
                        .font(.caption).frame(width: Layout.disclosureWidth)
                    Label {
                        Text(verbatim: row.name).accessibilityLabel(Text("Folder \(row.name)"))
                    } icon: {
                        Image(systemName: "folder")
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .revealedByFocus()
            .accessibilityValue(isOpen ? Text("Expanded") : Text("Collapsed"))
            .accessibilityIdentifier("tree:\(row.name)")
            if isOpen {
                FolderDirectoryView(snapshot: snapshot, id: row.id, path: child, tree: tree, owner: owner)
                    .padding(.leading, Layout.treeIconWidth)
            }
        case .file:
            let meta = row.reportFile.flatMap { model.index.files[$0] }
            HStack(spacing: Layout.tightSpacing) {
                if let meta, ![FileState.text, .tooLarge, .privateText].contains(meta.state) {
                    Text(verbatim: row.name)
                    Text(verbatim: meta.unopenedNote).font(.caption).foregroundStyle(.supportingText)
                } else {
                    Button {
                        if let known = row.reportFile {
                            model.openFile(known, after: true)
                        } else {
                            do { try model.openResource(row.id, in: tree.id, snapshot: snapshot) } catch { problem = errorSentence(error) }
                        }
                    } label: {
                        Label {
                            Text(verbatim: row.name)
                        } icon: {
                            Image(systemName: "doc")
                        }
                    }
                    .actionLink()
                    .accessibilityIdentifier("tree:\(row.name)")
                }
                if let file = row.reportFile, let item = tree.entries.first(where: { $0.file == file })?.item,
                    let placed = model.index.items[item]
                {
                    Button {
                        model.openItem(item, after: true)
                    } label: {
                        TagView(tag: RowTag(text: placed.kindName))
                    }.buttonStyle(.plain).revealedByFocus()
                }
            }
        case .cycle, .outside, .unavailable:
            HStack(spacing: Layout.tightSpacing) {
                Label {
                    Text(verbatim: row.name)
                } icon: {
                    Image(systemName: "link")
                }
                switch row.kind {
                case .cycle: Text("Symbolic link cycle")
                case .outside: Text("Outside this component folder")
                default: Text("can't be read")
                }
            }.font(.caption).foregroundStyle(.supportingText)
        }
    }

    /// Initially expands directories containing known configuration in small trees. Hidden items, dependencies, and
    /// directories without previews wait for the user to expand them.
    private func openByDefault(_ child: [String]) -> Bool {
        guard !tree.cut, tree.files <= Layout.openFolderUpTo else { return false }
        var parents: [String] = []
        for entry in tree.entries {
            parents = Array(parents.prefix(Int(entry.depth)))
            if entry.file == nil {
                parents.append(entry.name)
                if parents == child { return !entry.unlisted }
            }
        }
        return false
    }
}

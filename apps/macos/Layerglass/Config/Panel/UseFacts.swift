// Builds detail cards for the item's imports, references, backreferences, and other tools reading the same file.
// Clicking a relationship uses registered IDs to open the source or navigate to the corresponding tool.

import SwiftUI

/// Lists imports, links, selections, and files named in commands, one per row. Users can click the ones Layerglass
/// found.
struct UseFacts: View {
    /// The label in the left column.
    let label: String
    /// The resources in use.
    let uses: [Use]
    @Environment(ConfigurationModel.self) private var model

    /// Lists a file only once when a command names it several times at different positions on the same line.
    private var distinct: [Use] {
        var seen: Set<Use> = []
        return uses.filter { use in
            var same = use
            same.written = nil
            return seen.insert(same).inserted
        }
    }

    /// Shows references in declaration order. Accessible references with a registered item or file can be opened.
    /// Others show their name and status.
    var body: some View {
        let uses = distinct
        if !uses.isEmpty {
            FactRow(label: label) {
                ForEach(Array(uses.enumerated()), id: \.offset) { _, use in
                    UseLine(use: use)
                }
            }
        }
    }
}

/// Shows a reference as written in the file with a short explanation beside it. Clicking a resolved reference opens it
/// in the detail column.
private struct UseLine: View {
    /// The referenced resource.
    let use: Use
    @Environment(ConfigurationModel.self) private var model

    /// Fits the reference path and purpose into the available width while preserving the action that opens the target.
    var body: some View {
        // Keep the path and explanation on one line when they fit. If the path wraps, put the explanation below the
        // entire path so it doesn't interrupt it.
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                text.lineLimit(1)
                noteText
            }
            VStack(alignment: .leading, spacing: 0) {
                text
                noteText
            }
        }
    }

    /// The reference as written in the file, shown as a link when the target was found.
    @ViewBuilder private var text: some View {
        if canOpen {
            Button(action: open) {
                Text(verbatim: use.text)
                    .font(.body.monospaced())
                    .multilineTextAlignment(.leading)
            }
            .actionLink()
        } else {
            Text(verbatim: use.text)
                .font(.body.monospaced())
                .foregroundStyle(.supportingText)
        }
    }

    @ViewBuilder private var noteText: some View {
        if let note {
            Text(verbatim: note)
                .font(.caption)
                .foregroundStyle(.supportingText)
        }
    }

    /// Allows opening resolved references and imports beyond four hops. The files beyond that limit exist even though
    /// Claude Code doesn't read them.
    private var canOpen: Bool {
        (use.state == .found || use.state == .tooDeep) && (use.item != nil || use.file != nil)
    }

    /// Opens the target item. Opens the file if there's no item or the item belongs to another page, such as a
    /// different setup or project.
    private func open() {
        if let item = use.item, model.index.items[item] != nil {
            model.openItem(item, after: true)
        } else if let file = use.file {
            model.openFile(file, after: true)
        }
    }

    /// Indicates a missing target, an import beyond four hops, a network location, a folder, or a name alone. Links
    /// show "read when needed".
    private var note: String? {
        if let problem = use.problem { return problem.summary }
        return switch use.state {
        case .missing:
            use.how == .memory ? String(localized: "not written yet") : String(localized: "doesn't exist")
        case .tooDeep: String(localized: "more than four hops, not read")
        case .network: String(localized: "A network location: not read, not looked up")
        case .unavailable: String(localized: "The target could not be checked")
        case .folder: String(localized: "a folder")
        case .nameOnly: String(localized: "no file on this Mac goes by this name")
        case .found: use.how == .link ? String(localized: "read when needed") : nil
        }
    }
}

/// Links to each item that imports, links to, selects, enables or disables this target, or names it in a command. The
/// rules compute these relationships in `used_by`.
struct UsedByFacts: View {
    /// The item or file ID. Includes both IDs when the file is itself an item.
    let ids: [String]
    @Environment(ConfigurationModel.self) private var model

    /// Looks up what uses the file or item by ID and shows links to those entries.
    var body: some View {
        let list = ids.flatMap { model.usedBy[$0] ?? [] }
        if !list.isEmpty {
            FactRow(label: String(localized: "Used by")) {
                ForEach(Array(list.enumerated()), id: \.offset) { _, used in
                    HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                        Button {
                            model.openItem(used.by, after: true)
                        } label: {
                            // Keep even long names on one line by truncating in the middle.
                            Text(verbatim: name(of: used.by))
                                .font(.body.monospaced())
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                        .actionLink()
                        Text(verbatim: used.how.byLabel)
                            .font(.caption)
                            .foregroundStyle(.supportingText)
                    }
                }
            }
        }
    }

    /// Usually shows the referring item's name. Several hooks can run the same script, so use the event and any
    /// `matcher` to distinguish them instead of repeating the command.
    private func name(of id: String) -> String {
        guard let item = model.index.items[id]?.item else { return id }
        return item.hookAction?.place ?? item.name
    }
}

/// Shows other tools reading the same file on disk, as determined by `shared_with` in the rules. Each tool's logo and
/// name link to its item. If the paths differ, for example because each tool has its own symbolic link, the other
/// tool's path follows its name.
struct SharedFacts: View {
    /// The item or file ID.
    let ids: [String]
    @Environment(ConfigurationModel.self) private var model

    /// Shows another tool reading the same file. Includes that tool's path if the two tools reach the file differently.
    var body: some View {
        let list = ids.flatMap { model.sharedWith($0) }
        if !list.isEmpty {
            FactRow(label: String(localized: "Also configured for")) {
                ForEach(Array(list.enumerated()), id: \.offset) { _, shared in
                    HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                        Button {
                            model.openShared(shared)
                        } label: {
                            HStack(spacing: Layout.tightSpacing) {
                                ToolBadge(tool: shared.by, size: Layout.miniBadgeSize)
                                Text(verbatim: shared.by.name)
                            }
                        }
                        .actionLink()
                        .accessibilityIdentifier("shared:\(shared.by)")
                        if let path = otherPath(shared) {
                            Text(verbatim: path)
                                .font(.caption)
                                .foregroundStyle(.supportingText)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }
                }
            }
        }
    }

    /// The other tool's path if it differs from this one, or `nil` to avoid repeating the same path.
    private func otherPath(_ shared: SharedWith) -> String? {
        // For an item ID, use the item's file. Otherwise the ID already identifies the file on this side.
        let mine = model.index.items[shared.target]?.item.file ?? shared.target
        guard shared.file != mine else { return nil }
        return model.index.files[shared.file]?.path
    }
}

extension UseHow {
    /// Describes how the entry listed under "Used by" uses this item.
    var byLabel: String {
        switch self {
        case .import: String(localized: "imports it")
        case .link: String(localized: "links to it, read when needed")
        case .select: String(localized: "picks it")
        case .switch: String(localized: "turns it on or off")
        case .run: String(localized: "runs it as a command")
        case .argument: String(localized: "names it in command arguments")
        case .credential: String(localized: "its command names it")
        case .preload: String(localized: "preloads it")
        case .memory: String(localized: "its memory")
        case .has: String(localized: "written under it")
        }
    }
}

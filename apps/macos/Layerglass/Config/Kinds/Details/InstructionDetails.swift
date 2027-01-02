// Shows instructions, memory directories and command rules by item type. ItemDetailView supplies the selected item.
// File navigation follows registered sources and imports to open the corresponding contents.

import SwiftUI

/// A CLAUDE.md file, an imported file, a rule or a Codex AGENTS.md file.
struct MemoryDetail: View {
    /// The selected item.
    let item: Item
    /// The item's own contents.
    let memory: Memory
    /// The item's file.
    let file: FileMeta

    /// Shows the instructions along with where they're read from and how they relate to imports.
    var body: some View {
        DetailTitle(name: item.name, note: memory.hint)
        FactsCard {
            if let off = memory.off {
                OffFact(label: off.instructionHeading, reason: off.reason)
            }
            PlaceFacts(item: item, file: file)
            UseFacts(label: String(localized: "Imports"), uses: memory.uses.filter { $0.how == .import })
            UseFacts(label: String(localized: "Links"), uses: memory.uses.filter { $0.how == .link })
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
            if !memory.paths.isEmpty {
                FactRow(label: String(localized: "Read for")) {
                    TagRow(tags: memory.paths.map { RowTag(text: $0, style: .mono) })
                }
            }
        }
        FileTextCard(file: file, bodyOnly: true)
    }
}

/// Shows a folder of Codex-generated memory, the keys that turn memory on or off and what Codex wrote in the folder.
/// The filenames are undocumented, so the view doesn't assign a purpose to each file.
struct MemoriesDetail: View {
    /// The memory folder item.
    let item: Item
    /// The item's own contents.
    let memories: Memories

    /// Shows the memory directory along with switches and paths explicitly written in the configuration. Users can
    /// expand the directory one level at a time.
    var body: some View {
        DetailTitle(name: item.name)
        FactsCard {
            FactRow(label: String(localized: "Location")) {
                PlaceText(path: memories.folder.path, linkTo: memories.folder.linkTo)
            }
            UseFacts(label: String(localized: "Switch"), uses: memories.switches)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        Card {
            CardRow {
                FolderTreeView(folder: memories.folder)
            }
        }
    }
}

/// Groups commands in a Codex rules file into those allowed, those requiring confirmation and those forbidden. Each
/// rule includes its stated reason. The full file follows.
struct CommandRulesDetail: View {
    /// The rules file item.
    let item: Item
    /// The rules in the file.
    let rules: CommandRules
    /// The rules file.
    let file: FileMeta

    var body: some View {
        DetailTitle(name: item.name)
        FactsCard {
            decision(String(localized: "Allowed"), rules.allow)
            decision(String(localized: "Asks first"), rules.prompt)
            decision(String(localized: "Refused"), rules.forbidden)
            PlaceFacts(item: item, file: file)
        }
        FileTextCard(file: file)
    }

    /// The rules for one decision. Omits the row if there are none.
    @ViewBuilder private func decision(_ label: String, _ list: [CommandRule]) -> some View {
        if !list.isEmpty {
            FactRow(label: label) {
                // The same rule can appear twice. Distinguish occurrences by position.
                ForEach(Array(list.enumerated()), id: \.offset) { _, rule in
                    VStack(alignment: .leading, spacing: 0) {
                        Text(verbatim: rule.pattern)
                            .font(.body.monospaced())
                        if let why = rule.justification {
                            Text(verbatim: why)
                                .font(.caption)
                                .foregroundStyle(.supportingText)
                        }
                    }
                }
            }
        }
    }
}

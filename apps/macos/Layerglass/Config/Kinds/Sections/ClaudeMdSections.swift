// KindSections builds rows from the snapshot's instructions and imports. Imported files appear immediately after the
// files that import them. Rules have a separate group.

import Foundation

extension KindSections {
    /// Groups CLAUDE.md and rules separately and shows each group's folder beside its name.
    static func claudeMd(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let groups: [(group: ItemGroup, place: String)] = [(.claudeMd, setup.home), (.rules, "\(setup.home)/rules")]
        return groups.compactMap { group, place in
            let items = kind.items.filter { $0.group == group }
            guard !items.isEmpty else { return nil }
            return ListSection(
                id: "claudeMd.\(group)", title: group.label,
                detail: linked(place, to: index.folderLinks[place]),
                rows: items.map { .item(memoryRow($0)) })
        }
    }

    /// Builds a row for a CLAUDE.md file, an imported file or a rule. Shows the name and first heading from the file,
    /// marks administrator-managed items and gives each path in a rule's `paths` its own tag. Indents imported files by
    /// the depth the core recorded while reading them (`Memory.depth`).
    static func memoryRow(_ item: Item, inReadOrder: Bool = false) -> ItemRow {
        guard case .memory(let memory) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        var tags: [RowTag] = []
        if !inReadOrder && item.source == .managed {
            tags.append(RowTag(text: Source.managed.label))
        }
        if !inReadOrder && memory.off != nil { tags.append(RowTag(text: String(localized: "Not selected by configuration"))) }
        tags += memory.paths.map { RowTag(text: $0, style: .mono) }
        return ItemRow(
            id: item.id, name: item.name, hint: memory.hint ?? "", tags: tags,
            depth: Int(memory.depth), off: memory.off != nil)
    }
}

// The project page lists CLAUDE.md and AGENTS.md in read order. Numbered files expected at session start come first,
// followed by files read only when needed. Imported files follow their importer immediately without a number. Each row
// labels its source. The rules compute the order in `rules::read_order` following "How CLAUDE.md files load" on the
// official memory page and Codex's "How Codex discovers guidance". Separate sections explain approval status and other
// inactive files.

import Foundation

extension KindSections {
    /// Lists instructions expected at session start, then those read on demand, then inactive files grouped by reason.
    /// Omits empty sections.
    static func readOrder(_ kind: Kind, order: ReadOrder) -> [ListSection] {
        guard !kind.items.isEmpty else { return [] }
        let items = Dictionary(kind.items.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let rows: [ListRow] = order.now.compactMap { slot in
            guard let item = items[slot.item] else { return nil }
            var row = readRow(item)
            row.number = slot.number.map(Int.init)
            return .item(row)
        }
        var sections = [
            ListSection(
                id: "\(kind.id).now", title: String(localized: "Expected at session start"),
                detail: String(localized: "In this order"), rows: rows)
        ]
        let later = order.later.compactMap { items[$0] }
        if !later.isEmpty {
            sections.append(
                ListSection(
                    id: "\(kind.id).later", title: String(localized: "Read only when needed"),
                    rows: later.map { .item(readRow($0)) }))
        }
        // List entries awaiting confirmation of approval alongside explicitly unselected entries. A missing approval
        // record doesn't imply the user declined.
        let inactive = order.idle.compactMap { items[$0] }
        let approvals: [MemoryOff] = [.externalApproval, .externalApprovalFalse]
        for reason in approvals {
            let rows = inactive.filter { $0.approvalReason == reason }
            guard !rows.isEmpty else { continue }
            let section = reason == .externalApproval ? "approval" : "unapproved"
            sections.append(
                ListSection(
                    id: "\(kind.id).\(section)", title: reason.instructionHeading,
                    rows: rows.map { .item(readRow($0)) }))
        }
        let idle = inactive.filter { $0.approvalReason == nil }
        if !idle.isEmpty {
            sections.append(
                ListSection(
                    id: "\(kind.id).idle", title: String(localized: "Not selected by configuration"),
                    rows: idle.map { .item(readRow($0)) }))
        }
        return sections.filter { !$0.rows.isEmpty }
    }

    /// A read-order row in the same format as the tool page, with an additional source tag.
    private static func readRow(_ item: Item) -> ItemRow {
        var row = memoryRow(item, inReadOrder: true)
        row.tags.append(item.source.tag)
        return row
    }
}

private extension Item {
    /// The core derives the approval reason from the project's own records to distinguish these files from others that
    /// weren't selected.
    var approvalReason: MemoryOff? {
        guard case .memory(let memory) = detail, let off = memory.off else { return nil }
        return off == .externalApproval || off == .externalApprovalFalse ? off : nil
    }
}

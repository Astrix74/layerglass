// Builds list rows from subagents in the current scope. Descriptions come from declaration files. The view passes the
// selected item's ID to the detail column.

import Foundation

extension KindSections {
    /// Groups subagents by source. Lists files Claude Code skips and Codex subagents missing required fields under
    /// "Written, but not loaded", with a reason on each row.
    static func subagents(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let codex = kind.id == .codexSubagents
        // The reason the subagent won't load, or `nil` if it will.
        let skip = { (item: Item) -> AgentSkip? in
            if case .subagent(let agent) = item.detail { agent.skip } else { nil }
        }
        let places = SourcePlaces(
            managed: codex ? "\(Places.codexSystem)/agents" : "\(Places.claudeManaged)/.claude/agents", user: "\(setup.home)/agents",
            project: [codex ? ".codex/agents" : ".claude/agents"])
        let loaded = kind.items.filter { skip($0) == nil }
        var sections = SourceGroups.sections(loaded, places: places, prefix: "\(kind.id)", index: index) { item in
            let description = if case .subagent(let agent) = item.detail { agent.description } else { String?.none }
            return ItemRow(id: item.id, name: item.name, hint: description ?? "")
        }
        let skipped = kind.items.compactMap { item in skip(item).map { (item, $0) } }
        if !skipped.isEmpty {
            sections.append(
                ListSection(
                    id: "\(kind.id).skipped", title: String(localized: "Written, but not loaded"),
                    rows: skipped.map { item, reason in
                        .item(
                            ItemRow(id: item.id, name: item.name, hint: reason.isDefinitionError ? "" : reason.reason, off: true))
                    }))
        }
        return sections
    }
}

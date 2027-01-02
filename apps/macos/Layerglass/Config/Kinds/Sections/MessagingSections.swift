// Extracts cross-session messaging from settings and builds rows by source. Groups Codex command rules by file and
// supplies the list with counts of rules that allow a command, ask for confirmation or forbid it.

import Foundation

extension KindSections {
    /// Groups `crossSessionInbound` settings by source and uses the first matching file path for each source label.
    static func messaging(_ kind: Kind, tool: ToolId, index: ReportIndex) -> [ListSection] {
        // The file that declares the setting shown in a given source's row.
        let place = { (source: Source) in
            kind.items.first { $0.source == source }.flatMap { index.files[$0.file]?.path }
        }
        let places = SourcePlaces(managed: place(.managed), user: place(.user))
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            settingRow(item, tool: tool, global: "")
        }
    }

    /// Groups Codex rules files by source and shows the count for each type of rule in each file's row.
    static func commandRules(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let places = SourcePlaces(user: "\(setup.home)/rules", project: [".codex/rules"])
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            guard case .commandRules(let rules) = item.detail else { return ItemRow(id: item.id, name: item.name) }
            var counts: [String] = []
            if !rules.allow.isEmpty { counts.append(String(localized: "\(rules.allow.count) allowed")) }
            if !rules.prompt.isEmpty { counts.append(String(localized: "\(rules.prompt.count) ask first")) }
            if !rules.forbidden.isEmpty { counts.append(String(localized: "\(rules.forbidden.count) refused")) }
            return ItemRow(id: item.id, name: item.name, hint: counts.joined(separator: " · "))
        }
    }
}

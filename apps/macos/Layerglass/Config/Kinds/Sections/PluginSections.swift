// Organizes plugins and language servers in the current scope into rows by kind. The snapshot supplies installation
// status and source. Row IDs open the corresponding details.

import Foundation

extension KindSections {
    /// The marketplace component of the ID for plugins in the skills folder, documented as `@skills-dir` in
    /// plugins/loading.
    static let skillsDir = "skills-dir"

    /// Groups plugins by marketplace in order of first appearance. The group for plugins in the skills folder shows
    /// that folder.
    static func plugins(_ kind: Kind, setup: Setup) -> [ListSection] {
        // The marketplace this plugin comes from.
        let market = { (item: Item) -> String in
            if case .plugin(let plugin) = item.detail { plugin.marketplace } else { "" }
        }
        var markets: [String] = []
        for item in kind.items where !markets.contains(market(item)) {
            markets.append(market(item))
        }
        return markets.map { name in
            let inSkills = name == skillsDir
            return ListSection(
                id: "\(kind.id).\(name)",
                title: inSkills ? String(localized: "In a skill folder") : String(localized: "Marketplace \(name)"),
                detail: inSkills ? "\(setup.home)/skills" : nil,
                rows: kind.items.filter { market($0) == name }.map { .item(pluginRow($0)) })
        }
    }

    /// Shows the plugin description, version and status. Dims the name unless the plugin is on or its status depends on
    /// an unknown context.
    private static func pluginRow(_ item: Item) -> ItemRow {
        guard case .plugin(let plugin) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        var tags: [RowTag] = []
        if let version = plugin.version {
            tags.append(RowTag(text: version, style: .mono))
        }
        tags.append(RowTag(text: plugin.state.label, style: plugin.state.tagStyle))
        return ItemRow(
            id: item.id, name: item.name, hint: plugin.description ?? "", tags: tags,
            off: plugin.state != .on && plugin.state != .contextUnknown)
    }

    /// Groups language servers by the plugin that supplies them. Each row lists the extensions and languages the server
    /// handles, such as `.rs → rust`.
    static func codeIntelligence(_ kind: Kind, index: ReportIndex) -> [ListSection] {
        SourceGroups.sections(kind.items, places: SourcePlaces(), prefix: "\(kind.id)", index: index) { item in
            guard case .languageServer(let server) = item.detail else { return ItemRow(id: item.id, name: item.name) }
            let languages = server.languages.map { "\($0.extension) → \($0.language)" }
            return ItemRow(id: item.id, name: item.name, hint: languages.joined(separator: ", "))
        }
    }
}

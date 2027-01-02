// Groups rows by source for each kind. Distinguishes administrator, project, local, personal and plugin sources. Items
// from the same plugin go into that plugin's group.

import Foundation

/// Rules for grouping by source.
enum SourceGroups {
    /// Older formats and locations among personal items get separate groups in this order after "Personal".
    static let apart: [ItemGroup] = [.commands, .codexOldSkills, .codexBundledSkills, .codexPrompts]

    /// Splits `items` into sections by source, skipping empty groups. Uses `places` for the source locations beside
    /// group names, `prefix` to keep section IDs unique on the page, `index` to look up plugins and files and `row` to
    /// turn each item into a row.
    static func sections(
        _ items: [Item], places: SourcePlaces, prefix: String, index: ReportIndex, row: (Item) -> ItemRow
    ) -> [ListSection] {
        // Each group has an ID, name, location and list of items.
        var groups: [(key: String, title: String, detail: String?, items: [Item])] = []
        // Group the remaining items by source, excluding plugin items and older formats.
        let own = { (source: Source) in
            items.filter { $0.source == source && $0.plugin == nil && !apart.contains($0.group) }
        }
        // Keep project items in the project group regardless of how they're written.
        let inProject = { (source: Source) in
            items.filter { $0.source == source && $0.plugin == nil }
        }
        groups.append(("managed", Source.managed.label, places.managed, own(.managed)))
        groups.append(("local", Source.local.label, places.local, inProject(.local)))
        for (offset, found) in projectFolders(inProject(.project), places: places.project, index: index).enumerated() {
            let key = offset == 0 ? "project" : "project.\(found.place ?? "")"
            groups.append((key, Source.project.label, found.place, found.items))
        }
        groups.append(("user", Source.user.label, places.user, own(.user)))
        for group in apart {
            let list = items.filter { $0.source == .user && $0.plugin == nil && $0.group == group }
            groups.append(("\(group)", group.label, places.apart[group], list))
        }
        groups.append(("synced", Source.synced.label, places.synced, own(.synced)))
        // Give each plugin its own group in order of first appearance.
        var plugins: [String] = []
        for item in items {
            if let plugin = item.plugin, !plugins.contains(plugin) { plugins.append(plugin) }
        }
        for plugin in plugins {
            let found = index.plugin(plugin)
            let title = String(localized: "Plugin \(found?.name ?? plugin)")
            groups.append((plugin, title, found?.version, items.filter { $0.plugin == plugin }))
        }
        return groups.filter { !$0.items.isEmpty }.map { group in
            ListSection(
                id: "\(prefix).\(group.key)", title: group.title,
                detail: group.detail.map { KindSections.linked($0, to: index.folderLinks[$0]) },
                rows: group.items.map { .item(row($0)) })
        }
    }

    /// Groups project items by their actual directories. When the user opens a subdirectory, both it and the repository
    /// root may contain `.claude/skills`, so each file's path determines its location. `places` lists project-relative
    /// paths. Items whose paths contain none of them share a group with no location label.
    static func projectFolders(
        _ items: [Item], places: [String], index: ReportIndex
    ) -> [(place: String?, items: [Item])] {
        var found: [(place: String?, items: [Item])] = []
        for item in items {
            // Append a slash before searching so `.claude/skills-old` won't match `.claude/skills`.
            let path = index.files[item.file].map { "\($0.path)/" } ?? ""
            let place = places.lazy.compactMap { place in
                path.range(of: "/\(place)/", options: .backwards).map { "\(path[..<$0.lowerBound])/\(place)" }
            }.first
            if let at = found.firstIndex(where: { $0.place == place }) {
                found[at].items.append(item)
            } else {
                found.append((place, [item]))
            }
        }
        return found
    }

    /// Labels an item's source at the top of the detail view and in search results. Plugin items get a label like
    /// "Plugin figma". For tools whose configuration is read file by file, the label matches the scope used to group
    /// the list, such as "Compatibility". Other items use the source name.
    static func sourceName(_ item: Item, index: ReportIndex) -> String {
        if let plugin = item.plugin, let found = index.plugin(plugin) {
            return String(localized: "Plugin \(found.name)")
        }
        // `source` distinguishes only administrator, project, and personal items. Two items with the same name may both
        // be personal, so use the more specific scope.
        if case .declaration(let fact) = item.detail { return fact.scope.label }
        return item.source.label
    }
}

extension ItemGroup {
    /// The group name for an older format or location listed separately.
    var label: String {
        switch self {
        case .claudeMd: "CLAUDE.md"
        case .rules: String(localized: "Rules")
        case .keybindings: FileRole.keybindings.label(name: "")
        case .themes: String(localized: "Custom themes")
        case .commands: String(localized: "Commands (older form)")
        case .codexPrompts: String(localized: "Custom prompts (no longer recommended; use skills)")
        case .codexOldSkills: String(localized: "Skills in the old place")
        case .codexBundledSkills: String(localized: "Skills that come with Codex")
        case .settings, .plain: ""
        }
    }
}

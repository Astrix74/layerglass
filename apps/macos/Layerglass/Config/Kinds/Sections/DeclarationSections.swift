// Tools whose configuration comes from files share this list. It groups items by source, using the scope and the
// directory or file. Scopes include personal, project and compatibility sources. Each row shows a description, status,
// transport and value. The core determines status, reasons and relationships. This code handles only grouping and
// wording.

import Foundation

extension KindSections {
    /// Items at the same scope level from the same directory or file.
    private struct DeclaredGroup {
        /// An ID unique within the page.
        let id: String
        /// The scope level.
        let scope: DeclarationScope
        /// The directory or file path, including the actual path when it passes through a link.
        let place: String?
        /// The file that declares the items. Groups organized by directory have no such file.
        let file: FileMeta?
        /// Items in the order supplied by the core.
        var items: [Item]
    }

    /// Groups items of one kind by source. Skills, instructions and other items with a file of their own are grouped by
    /// directory. Items declared in configuration files are grouped by file. Hook actions come first, grouped by event
    /// as in Claude Code and Codex. Hooks with only a name or folder stay grouped by source.
    static func declarations(_ kind: Kind, tool: ToolId, index: ReportIndex) -> [ListSection] {
        let actions = kind.items.filter { $0.hookAction != nil }
        var groups: [DeclaredGroup] = []
        var positions: [String: Int] = [:]
        for item in kind.items where item.hookAction == nil {
            guard case .declaration(let fact) = item.detail else { continue }
            let id = "\(fact.scope)/\(fact.folder?.path ?? item.file)"
            if let at = positions[id] {
                groups[at].items.append(item)
                continue
            }
            positions[id] = groups.count
            let file = fact.folder == nil ? index.files[item.file] : nil
            let place = fact.folder.map { linked($0.path, to: $0.linkTo) } ?? file.map { linked($0.path, to: $0.linkTo) }
            groups.append(DeclaredGroup(id: id, scope: fact.scope, place: place, file: file, items: [item]))
        }
        // List instructions in read order. For other categories, put sources closer to the current scope first and
        // preserve the core's order within each level.
        if kind.id != .codexInstructions {
            groups = groups.enumerated()
                .sorted { ($0.element.scope.order, $0.offset) < ($1.element.scope.order, $1.offset) }
                .map(\.element)
        }
        return hooks(actions, kind: kind.id, tool: tool, index: index)
            + groups.map { group in
                if kind.id == .settings, let file = group.file {
                    return settingsCard(group, file: file, tool: tool, index: index)
                }
                return ListSection(
                    id: group.id, title: group.scope.label, detail: group.place,
                    rows: group.items.map { .item(declarationRow($0, index: index)) })
            }
    }

    /// Builds a settings file card like those for Claude Code and Codex. Keys follow the documentation's groups. The
    /// count and a button to open the whole file appear on the right.
    private static func settingsCard(_ group: DeclaredGroup, file: FileMeta, tool: ToolId, index: ReportIndex) -> ListSection {
        let keys = group.items.filter { if case .declaration(let fact) = $0.detail { fact.setting != nil } else { false } }
        let count = file.hasCompleteKeyCount && !keys.isEmpty ? String(localized: "\(keys.count) keys") : nil
        return ListSection(
            id: group.id, title: group.place ?? file.path, detail: group.scope.label,
            card: FileCard(file: file.id, count: count),
            rows: keyRows(group.items, tool: tool) { declarationRow($0, index: index) })
    }

    /// Builds one row per declaration. Shows a description for items that take effect normally and the command or
    /// address for servers. For other items, explains why they don't take effect and leaves the description in details.
    static func declarationRow(_ item: Item, index: ReportIndex) -> ItemRow {
        guard case .declaration(let fact) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        var row = ItemRow(id: item.id, name: item.name)
        // Group undocumented keys under their own subheading to avoid repeating the explanation on each row.
        let isUnknownKey = fact.isUndocumented && fact.state == .declared
        row.tags = isUnknownKey ? [] : [fact.stateTag].compactMap { $0 }
        if fact.relations.contains(where: { $0.kind == .importedBy }) {
            row.tags.append(RowTag(text: String(localized: "Imported")))
        }
        if let server = fact.server { connect(&row, command: server.command, url: server.url) }
        if let reason = fact.explanation(index: index) {
            row.hint = reason
            row.hintMono = false
        } else if row.hint == nil {
            row.hint = isUnknownKey ? "" : fact.note ?? ""
        }
        // A list entry uses its value as written for its name, so there's no need to repeat it.
        row.value = fact.written.map(\.summary).flatMap { $0 == item.name ? nil : $0 } ?? fact.value
        row.valueMono = fact.written.map { !$0.shape.isNested } ?? true
        row.mono = fact.folder == nil && fact.category.isSetting
        row.wide = row.mono
        row.off = fact.state == .disabled || fact.state == .overridden
        return row
    }

    /// Formats the path and appends the real location when it goes through a symbolic link.
    static func linked(_ path: String, to target: String?) -> String {
        target.map { "\(path) → \($0)" } ?? path
    }

    /// Tags items whose own entry point is a symbolic link. All seven tools use the same label. If the entire directory
    /// is a link, shows it beside the group name only.
    static func markingLinks(_ sections: [ListSection], index: ReportIndex) -> [ListSection] {
        sections.map { section in
            var section = section
            section.rows = section.rows.map { row in
                guard case .item(var line) = row, let item = index.items[line.id]?.item,
                    item.linkTarget(index: index) != nil
                else { return row }
                line.tags.append(RowTag(text: String(localized: "Link")))
                return .item(line)
            }
            return section
        }
    }
}

extension Item {
    /// The target of an entry point that's itself a symbolic link. Items declared inside other files have no entry
    /// point of their own.
    func linkTarget(index: ReportIndex) -> String? {
        switch detail {
        case .declaration(let fact): fact.link
        case .skill(let skill) where skill.folder != nil: skill.folder?.linkTo
        default: lines == nil ? index.files[file]?.linkTo : nil
        }
    }
}

extension DeclarationScope {
    /// Puts administrator and system groups first, followed by scopes from project to personal and finally extra
    /// locations and those for compatibility with other tools.
    fileprivate var order: Int {
        switch self {
        case .managed: 0
        case .system: 1
        case .project: 2
        case .parent: 3
        case .configuredWorkspace: 4
        case .defaultWorkspace: 5
        case .personal: 6
        case .configured: 7
        case .compatibility: 8
        }
    }
}

extension DeclarationCategory {
    /// Whether the item name is a configuration key that uses a monospaced font and the wider column.
    fileprivate var isSetting: Bool {
        switch self {
        case .agentSettings, .gateway, .includedConfiguration, .keyboardShortcuts, .models, .permissions, .providers, .settings,
            .terminalSettings:
            true
        case .agents, .commands, .extensions, .hooks, .instructions, .languageServers, .mcp, .plugins, .rules, .skills,
            .systemPrompt, .tools, .workflows:
            false
        }
    }
}

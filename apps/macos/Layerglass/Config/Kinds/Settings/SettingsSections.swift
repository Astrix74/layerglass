// Organizes settings, keyboard shortcuts, and custom themes into sections in the kind list. The core reference tables
// supply descriptions of keys, contexts, and actions.

import Foundation

extension KindSections {
    /// Builds settings cards and lists custom themes. `tool` determines how keys are grouped. `setup` supplies the
    /// global configuration path for "Takes effect only in".
    static func settings(_ kind: Kind, tool: ToolId, setup: Setup, index: ReportIndex) -> [ListSection] {
        var sections = kind.files.compactMap { file -> ListSection? in
            guard let meta = index.files[file] else { return nil }
            let items = kind.items.filter { $0.file == file && $0.group != .themes }
            let shortcuts = meta.role == .keybindings
            let count =
                shortcuts
                ? String(localized: "\(items.count) shortcuts") : String(localized: "\(items.count) keys")
            // On a format error, show only where it occurred. Omit the keys because we can't tell how many there are
            // without reading the file.
            let rows =
                meta.error != nil
                ? [] : shortcuts ? shortcutRows(items) : keyRows(items, tool: tool) { settingRow($0, tool: tool, global: setup.global) }
            return ListSection(
                id: "card.\(file)", title: meta.path, detail: meta.role?.label(name: meta.name),
                card: FileCard(file: file, count: meta.hasCompleteKeyCount ? count : nil), rows: rows)
        }
        let themes = kind.items.filter { $0.group == .themes }
        if !themes.isEmpty {
            sections.append(
                ListSection(
                    id: "settings.themes", title: ItemGroup.themes.label, detail: "\(setup.home)/themes",
                    rows: themes.map { .item(themeRow($0)) }))
        }
        return sections
    }

    /// Groups keys on a card under subheadings from the documentation for `tool`. Documented keys without a group
    /// follow the groups, and undocumented keys come last. Rows other than settings keys come first without a
    /// subheading. `row` turns an item into a row.
    static func keyRows(_ items: [Item], tool: ToolId, row: (Item) -> ItemRow) -> [ListRow] {
        let groups = Dictionary(grouping: items, by: KeyGroup.init)
        var rows = groups[.plain, default: []].map { ListRow.item(row($0)) }
        let titled: [(group: KeyGroup, title: String)] =
            tool.topics.map { (.topic($0.id), $0.name.current) }
            + [
                (.ungrouped, String(localized: "Other keys")),
                (.undocumented, String(localized: "Keys not in the docs")),
            ]
        for (group, title) in titled {
            guard let list = groups[group] else { continue }
            rows.append(.heading(Heading(id: "topic.\(list[0].file).\(group)", title: title, count: list.count)))
            rows += list.map { .item(row($0)) }
        }
        return rows
    }

    /// A row for one configuration file key, formatted the same way for every tool.
    static func keyRow(_ item: Item, tool: ToolId, index: ReportIndex) -> ItemRow {
        switch item.detail {
        case .setting: settingRow(item, tool: tool, global: "")
        case .configKey: configKeyRow(item, tool: tool)
        case .declaration, .memory, .keybinding, .theme, .skill, .languageServer, .plugin, .outputStyle, .mcpServer, .subagent,
            .workflow, .hook, .memories, .commandRules:
            declarationRow(item, index: index)
        }
    }

    /// The description beside a settings key. A key without a documentation group doesn't match the documented key, so
    /// it gets no description.
    static func settingSentence(_ setting: Setting, tool: ToolId) -> String? {
        setting.topic == nil ? nil : tool.sentence(forKey: setting.key, in: .config)
    }

    /// A settings row with the key name, catalog description, and value. If the key or value takes effect only in other
    /// files, the row identifies them.
    static func settingRow(_ item: Item, tool: ToolId, global: String) -> ItemRow {
        guard case .setting(let setting) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        var tags: [RowTag] = []
        if let reason = setting.trust.reason {
            tags.append(RowTag(text: reason, style: .warn))
        }
        if !setting.onlyIn.isEmpty {
            let places = setting.onlyIn.map { $0.label(global: global) }.joined(separator: " / ")
            tags.append(RowTag(text: String(localized: "Takes effect only in \(places)"), style: .warn))
        }
        return ItemRow(
            id: item.id, name: item.name, hint: settingSentence(setting, tool: tool) ?? "", tags: tags, value: setting.value.summary,
            valueMono: !setting.value.shape.isNested, mono: true, wide: true)
    }

    /// Groups shortcuts by context in file order. Each group starts with a subheading followed by the context
    /// description. Each row shows a key, its action's description, and the action on the far right. Keys unbound with
    /// `null` in the file show "Unbound".
    static func shortcutRows(_ items: [Item]) -> [ListRow] {
        // The context for a key binding.
        let context = { (item: Item) -> String in
            if case .keybinding(let binding) = item.detail { binding.context } else { "" }
        }
        var contexts: [String] = []
        for item in items where !contexts.contains(context(item)) {
            contexts.append(context(item))
        }
        var rows: [ListRow] = []
        for name in contexts {
            let list = items.filter { context($0) == name }
            rows.append(
                .heading(
                    Heading(
                        id: "context.\(list[0].file).\(name)", title: name, note: CatalogText.keybindingContext(name),
                        count: list.count)))
            rows += list.map { item in
                let action = if case .keybinding(let binding) = item.detail { binding.action } else { String?.none }
                return .item(
                    ItemRow(
                        id: item.id, name: item.name, hint: action.flatMap(CatalogText.keybindingAction) ?? "",
                        value: action ?? String(localized: "Unbound"), valueMono: action != nil, mono: true,
                        wide: true))
            }
        }
        return rows
    }

    /// A custom theme row shows the filename and theme name. The preset the theme is based on appears on the right.
    private static func themeRow(_ item: Item) -> ItemRow {
        guard case .theme(let theme) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        let tags = theme.base.map { [RowTag(text: $0, style: .mono)] } ?? []
        return ItemRow(id: item.id, name: item.name, hint: theme.label ?? "", tags: tags)
    }
}

/// The group a key belongs to on a settings card.
private enum KeyGroup: Hashable, CustomStringConvertible {
    /// An entry other than a settings key, such as a shortcut or a file that couldn't be read at all.
    case plain
    /// Stores the ID of a group from the official documentation.
    case topic(String)
    /// The documentation lists the key without assigning it to a group.
    case ungrouped
    /// The documentation doesn't list the key.
    case undocumented

    /// Uses the group and documented key name the core looked up for this item. The Claude Code settings reference
    /// groups every key, so a key without a group is undocumented.
    init(_ item: Item) {
        switch item.detail {
        case .setting(let setting):
            self = setting.topic.map(Self.topic) ?? .undocumented
        case .configKey(let key):
            self = key.topic.map(Self.topic) ?? (key.docKey == nil && !key.documentedBelow ? .undocumented : .ungrouped)
        case .declaration(let fact):
            // Skip grouping for tools without a catalog and for keyboard shortcut files.
            guard let setting = fact.setting, fact.category != .keyboardShortcuts, !fact.tool.topics.isEmpty else {
                self = .plain
                return
            }
            self = setting.topic.map(Self.topic) ?? (fact.isUndocumented ? .undocumented : .ungrouped)
        case .memory, .keybinding, .theme, .skill, .languageServer, .plugin, .outputStyle, .mcpServer, .subagent, .workflow,
            .hook, .memories, .commandRules:
            self = .plain
        }
    }

    /// The last part of the subheading ID, unique within the card.
    var description: String {
        switch self {
        case .plain: "plain"
        case .topic(let id): id
        case .ungrouped: "ungrouped"
        case .undocumented: "none"
        }
    }
}

extension FileMeta {
    /// The listed keys represent only a partial result if the file is malformed, exceeds the read limit, or can't be
    /// accessed.
    var hasCompleteKeyCount: Bool { state == .text && error == nil && definitionIssues.isEmpty }
}

// Groups Codex settings by reference section. The core catalog supplies field descriptions. For MCP servers and
// plugins, the text names the kind that lists the entries.

import Foundation

extension KindSections {
    /// Shows one card per Codex configuration file.
    static func codexConfig(_ kind: Kind, tool: ToolId, index: ReportIndex) -> [ListSection] {
        kind.files.compactMap { file -> ListSection? in
            guard let meta = index.files[file] else { return nil }
            let items = kind.items.filter { $0.file == file }
            return ListSection(
                id: "card.\(file)", title: meta.path, detail: meta.role?.label(name: meta.name),
                card: FileCard(file: file, count: meta.hasCompleteKeyCount ? String(localized: "\(items.count) keys") : nil),
                rows: meta.error == nil ? keyRows(items, tool: tool) { configKeyRow($0, tool: tool) } : [])
        }
    }

    /// A row for a Codex configuration key with its name, description from the configuration reference, and value.
    static func configKeyRow(_ item: Item, tool: ToolId) -> ItemRow {
        guard case .configKey(let key) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        let sentence = keySentence(item.name, key: key, tool: tool)
        return ItemRow(
            id: item.id, name: item.name, hint: sentence ?? "", value: key.value.summary,
            valueMono: !key.value.shape.isNested, mono: true, wide: true)
    }

    /// The catalog description beside a Codex configuration key. `name` is the key as written in the file. If a table
    /// lacks its own description, shows descriptions for its entries or names the kind that lists each entry. For other
    /// keys, Layerglass omits the description if the documentation provides none.
    static func keySentence(_ name: String, key: ConfigKey, tool: ToolId) -> String? {
        if let sentence = key.docKey.flatMap({ tool.sentence(forKey: $0, in: key.domain) }) { return sentence }
        guard key.domain == .config else { return nil }
        switch name {
        case "mcp_servers": return String(localized: "Each one is listed under MCP")
        case "plugins": return String(localized: "Each one is listed under Plugins")
        case "projects": return tool.sentence(forKey: "projects.<path>.trust_level", in: key.domain)
        case "model_providers": return tool.sentence(forKey: "model_providers.<id>", in: key.domain)
        default: return nil
        }
    }
}

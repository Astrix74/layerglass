// Builds groups and rows from the MCP items in the current scope. The core determines whether connections take effect.
// Detail navigation uses the original item IDs.

import Foundation

extension KindSections {
    /// Groups servers by source. Each row shows the command or address, transport and reason for any restrictions.
    /// Environment variables, request headers and similar details stay in the detail view.
    static func mcp(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let codex = kind.id == .codexMcp
        let places = SourcePlaces(
            managed: codex ? "\(Places.codexSystem)/config.toml" : "\(Places.claudeManaged)/managed-mcp.json",
            user: setup.global, project: [codex ? ".codex/config.toml" : ".mcp.json"], local: setup.global)
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            guard case .mcpServer(let server) = item.detail else { return ItemRow(id: item.id, name: item.name) }
            var tags: [RowTag] = []
            if server.diagnostic != nil {
                tags.append(RowTag(text: String(localized: "Invalid declaration"), style: .warn))
            } else if let off = server.off {
                tags.append(RowTag(text: off.label, style: .warn))
            }
            var row = ItemRow(
                id: item.id, name: item.name, tags: tags,
                off: server.diagnostic != nil || (server.off != nil && server.off?.isUnknown != true))
            connect(&row, command: server.command, url: server.url)
            return row
        }
    }

    /// Shows how to connect in the server row. Uses the command for a local process and the address for a remote
    /// connection. Leaves the space blank but aligned with other rows if both are absent.
    static func connect(_ row: inout ItemRow, command: String?, url: String?) {
        row.hint = command ?? url ?? ""
        row.hintMono = true
        if command != nil {
            row.tags.append(RowTag(text: String(localized: "Local process")))
        } else if url != nil {
            row.tags.append(RowTag(text: String(localized: "Remote")))
        }
    }
}

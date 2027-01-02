// Extracts the parts of a declaration that lists and details show, including a setting's description and value or a
// server's command or address. The core has already read the content at its location in the file.

import Foundation

extension Kind {
    /// Whether items of this kind use a common declaration type with status and source on each item. Claude Code and
    /// Codex items have their own detail types.
    var isDeclared: Bool {
        if case .declaration = items.first?.detail { true } else { false }
    }
}

extension ProjectData {
    /// Whether any item requires the user to trust this project in the original tool before it takes effect.
    var waitsForTrust: Bool {
        kinds.contains { kind in
            kind.items.contains { item in
                if case .declaration(let fact) = item.detail { fact.reason == .trustRequired } else { false }
            }
        }
    }
}

extension Declaration {
    /// A setting key in a configuration file, or `nil` for other items.
    var setting: DeclarationSetting? {
        if case .setting(let setting) = content { setting } else { nil }
    }

    /// Connection details for an MCP server, or `nil` for other items.
    var server: DeclarationServer? {
        if case .server(let server) = content { server } else { nil }
    }

    /// A hook action's event, match conditions and what it runs, or `nil` for other items.
    var hook: DeclarationHook? {
        if case .hook(let hook) = content { hook } else { nil }
    }

    /// The value as written in the file. Servers, hook actions and whole files have no such value.
    var written: Value? {
        switch content {
        case .setting(let setting): setting.value
        case .value(let value): value
        case .server, .hook, nil: nil
        }
    }

    /// The catalog description for this key.
    var sentence: String? {
        guard let setting, let key = setting.docKey else { return nil }
        return tool.sentence(forKey: key, in: setting.domain)
    }

    /// Whether the key and all keys beneath it are absent from the official documentation. Skips this check for tools
    /// without a catalog and for keyboard shortcut files, where users supply their own keys.
    var isUndocumented: Bool {
        guard let setting, category != .keyboardShortcuts, !tool.topics.isEmpty else { return false }
        return setting.docKey == nil && !setting.documentedBelow
    }

    /// The line below the name shows the file's own description or the catalog description for a setting key. If the
    /// documentation omits the key, the line says so.
    var note: String? {
        description ?? sentence ?? (isUndocumented ? String(localized: "Not in the docs") : nil)
    }
}

// Views get catalog names and descriptions here instead of calling the generated API directly. The single catalog lives
// in the Rust core's `catalog/` directory. The interface language determines whether views get Chinese or English.

import Foundation
import Synchronization

extension ToolId {
    /// Shares the list used for scanning and search. Tool names stay the same across languages and snapshots, so the
    /// window fetches them across the bridge only once.
    static let supported = supportedTools()
    private static let names = Dictionary(uniqueKeysWithValues: supported.map { ($0, toolName(tool: $0)) })

    /// The tool's product name, such as Claude Code. It's the same in both languages.
    var name: String { Self.names[self] ?? toolName(tool: self) }

    /// The official documentation page for the tool's "Source files" section in the interface language.
    var allFilesDocs: String? { Layerglass.allFilesDocs(tool: self)?.current }

    /// The catalog entry for a kind in this tool, including its name, documentation page, and a brief description.
    /// Returns `nil` if the tool hasn't registered the kind.
    func info(for kind: KindId) -> KindInfo? { CatalogText.kindInfo(kind, of: self) }

    /// The name the tool's official documentation uses for a kind in the interface language. For example, ZCode calls
    /// subagents "子智能体" in Chinese.
    func name(for kind: KindId) -> String { info(for: kind)?.name.current ?? "" }

    /// Groups for settings keys in catalog order. Empty for tools without a catalog yet.
    var topics: [Topic] { CatalogText.topics[self] ?? [] }

    /// The tool's hook events in official documentation order, with a description of when each occurs.
    var hookEvents: [HookEvent] { CatalogText.hookEvents[self] ?? [] }

    /// Returns the description of a key in a settings file of type `domain` in the interface language. Uses the
    /// documented spelling of `key` and returns `nil` if the documentation omits it.
    func sentence(forKey key: String, in domain: ConfigDomain) -> String? {
        settingSentence(tool: self, domain: domain, written: key)?.current
    }

    /// Returns the description of `field` for this type of item in the interface language, or `nil` if the
    /// documentation omits it.
    func sentence(forField field: String, of owner: FieldOwner) -> String? {
        fieldSentence(tool: self, owner: owner, field: field)?.current
    }
}

/// Fetches each fixed catalog from the core on first use and reuses it thereafter.
enum CatalogText {
    static let topics = perTool(settingTopics)
    static let hookEvents = perTool(Layerglass.hookEvents)
    /// Caches requested descriptions by tool and kind. Views usually request names on the main thread, but other
    /// threads can request them too. A `Mutex` protects reads and writes from races.
    private static let kindInfos = Mutex<[ToolId: [KindId: KindInfo?]]>([:])

    /// Returns the catalog entry for a kind in a tool. Every sidebar row and tab needs the name, so it fetches the
    /// entry from the core once and reuses the cached result.
    static func kindInfo(_ kind: KindId, of tool: ToolId) -> KindInfo? {
        kindInfos.withLock { known in
            // Looking up an optional value in a dictionary gives a double optional. Unwrapping the outer layer with `if
            // let` tells us whether we've requested the entry before.
            if let info = known[tool]?[kind] { return info }
            let info = Layerglass.kindInfo(tool: tool, kind: kind)
            known[tool, default: [:]][kind] = info
            return info
        }
    }

    /// Requests the same type of list from the core for each tool.
    private static func perTool<Entry>(_ list: (ToolId) -> [Entry]) -> [ToolId: [Entry]] {
        Dictionary(uniqueKeysWithValues: ToolId.supported.map { ($0, list($0)) })
    }

    /// The keyboard shortcuts page's description of a context, or `nil` if the documentation omits it.
    static func keybindingContext(_ name: String) -> String? {
        Layerglass.keybindingContext(name: name)?.current
    }

    /// The keyboard shortcuts page's description of an action, or `nil` if the documentation omits it, as when a key is
    /// bound to a command.
    static func keybindingAction(_ action: String) -> String? {
        Layerglass.keybindingAction(action: action)?.current
    }
}

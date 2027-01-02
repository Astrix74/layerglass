// Maps each file ID to its metadata and each displayed setup's item IDs to their tools and kinds. The report supplies
// only lists. List pages use this index for plugin names, versions, and full file paths. The detail column looks up
// items by ID. Several setups may read the same file, so the index includes items only from the setups on screen.

/// An item with the tool and kind it belongs to.
struct Placed: Sendable {
    /// The item itself.
    let item: Item
    /// The item's kind.
    let kind: KindId
    /// The item's tool.
    let tool: ToolId

    var kindName: String { tool.name(for: kind) }
    /// The page the detail column's documentation button opens in the interface language.
    var docs: String? { itemDocs(tool: tool, item: item, kind: kind)?.current }
}

/// The report index. A new report or a change to the displayed setup rebuilds it.
struct ReportIndex: Sendable {
    /// Maps file IDs to metadata including path, line count, and error locations.
    private(set) var files: [String: FileMeta] = [:]
    /// Keeps source directories only for each tool's current setup. Project queries regroup them under the same
    /// configuration root.
    private(set) var sources: [ToolId: (home: String, folders: [TopFolder])] = [:]
    /// Maps directories reached through symbolic links to their actual locations.
    private(set) var folderLinks: [String: String] = [:]
    /// Maps item IDs to items and their locations.
    private(set) var items: [String: Placed] = [:]

    /// An empty index for use until the first read finishes.
    init() {}

    /// Stores only setup IDs the core selected. The window leaves fallback decisions for invalid selections to the
    /// core.
    private(set) var selected: [ToolId: String] = [:]
    /// Each scope specifies the order of instructions and which skills each tool can invoke.
    var facts: [ToolId: ScopeFacts] = [:]

    /// Associates the effective IDs returned by the rules with the same report in the background.
    init(report: Report, scopes: [SetupDiagnostics]) {
        var selected = Dictionary(uniqueKeysWithValues: scopes.map { ($0.tool, $0.setup) })
        // Local diagnostics omit project-only tools. Index one for the project page only if it has exactly one setup
        // and that setup includes an authorized project.
        for tool in report.tools where tool.status == .projectOnly {
            guard tool.setups.count == 1, let setup = tool.setups.first,
                setup.projects.contains(where: { $0.preview })
            else { continue }
            selected[tool.id] = setup.id
        }
        let setups = report.tools.compactMap { tool -> (ToolId, Setup)? in
            guard let id = selected[tool.id] else { return nil }
            return tool.setups.first { $0.id == id }.map { (tool.id, $0) }
        }
        self.init(report: report, setups: setups)
        self.selected = selected
        facts = Dictionary(uniqueKeysWithValues: scopes.map { ($0.tool, $0.facts) })
    }

    /// Keeps invocation options separate from original declarations. Switching to a project uses the result after
    /// project overrides.
    func access(_ id: String) -> SkillAccess {
        guard let tool = items[id]?.tool else { return .unavailable }
        return facts[tool]?.skills[id] ?? .unavailable
    }

    /// Indexes all files in `report` and every item in `setups`, the setup displayed for each tool.
    init(report: Report, setups: [(tool: ToolId, setup: Setup)]) {
        files.reserveCapacity(report.files.count)
        for file in report.files {
            files[file.id] = file
        }
        folderLinks = Dictionary(report.folderLinks.map { ($0.path, $0.target) }, uniquingKeysWith: { first, _ in first })
        for (tool, setup) in setups {
            add(setup.kinds, tool: tool)
            sources[tool] = (setup.home, FileTree.topFolders(setup.files, metas: files, first: [setup.home]))
        }
    }

    /// The actual location of `path` when its containing directory is reached through a symbolic link, or `nil`
    /// otherwise.
    func realPlace(_ path: String) -> String? {
        guard !folderLinks.isEmpty else { return nil }
        var folder = path[...]
        while let slash = folder.lastIndex(of: "/") {
            folder = folder[..<slash]
            if let target = folderLinks[String(folder)] { return target + path[slash...] }
        }
        return nil
    }

    /// Adds items from `kinds` under `tool`. The project page adds the project's effective kinds again. For duplicate
    /// IDs, the later entry wins, so project-specific state such as a hook disabled by project settings overrides the
    /// tool page's state.
    mutating func add(_ kinds: [Kind], tool: ToolId) {
        for kind in kinds {
            for item in kind.items {
                items[item.id] = Placed(item: item, kind: kind.id, tool: tool)
            }
        }
    }

    /// Replaces the selected tool's index with the entire effective project scope. Plugin items excluded by the project
    /// mustn't appear in details through personal configuration.
    mutating func replace(tool: ToolId, kinds: [Kind], facts: ScopeFacts) {
        items = items.filter { $0.value.tool != tool }
        add(kinds, tool: tool)
        self.facts[tool] = facts
    }

    /// Keeps only the file and directory indexes, omitting items and whether they take effect.
    var filesOnly: ReportIndex {
        var copy = self
        copy.items = [:]
        copy.facts = [:]
        return copy
    }

    /// A plugin item's name and version, such as `figma 2.3.0`, shown beside the group title when a kind groups items
    /// by plugin. Returns `nil` if the lookup fails.
    func plugin(_ id: String) -> (name: String, version: String?)? {
        guard let placed = items[id] else { return nil }
        if case .plugin(let plugin) = placed.item.detail {
            return (placed.item.name, plugin.version)
        }
        return (placed.item.name, nil)
    }
}

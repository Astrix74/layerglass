// Reads the plugin item's installation records, the settings that enable or disable it and where they come from, and
// the components it supplies. ItemDetailView uses these details. Clicking components and registered files lets users
// trace relationships between the plugin and its language servers.

import SwiftUI

/// Details for one plugin.
struct PluginDetail: View {
    /// The item, named after the part of the plugin ID before `@`.
    let item: Item
    /// The plugin's contents.
    let plugin: Plugin
    /// The plugin's kind.
    let kind: KindId
    /// The plugin's tool. Its catalog supplies the field descriptions.
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Shows the plugin's installation records, settings that enable or disable it and components. Registered sources
    /// open in the detail column.
    var body: some View {
        DetailTitle(
            name: item.name, tag: RowTag(text: plugin.state.label, style: plugin.state.tagStyle),
            note: plugin.description)
        FactsCard {
            switch plugin.state {
            // The status already follows the title. Label the explanation on the left with "Why" to avoid repeating the
            // status.
            case .missing:
                OffFact(
                    label: String(localized: "Why"),
                    reason: String(localized: "A settings file turns it on, but it isn't on this Mac"))
            case .invalid:
                OffFact(
                    label: String(localized: "Why"),
                    reason: String(
                        localized: "Its manifest is missing, can't be read, or has fields the tool rejects, so the plugin doesn't load"))
            case .incompatible:
                OffFact(
                    label: String(localized: "Why"),
                    reason: String(localized: "It asks for a version of the tool that doesn't match the one on this Mac"))
            case .conflict:
                OffFact(
                    label: String(localized: "Why"),
                    reason: String(
                        localized:
                            "Its plugin.json and its marketplace entry both declare what it holds, so Claude Code doesn't load it"
                    ))
            case .restricted:
                OffFact(
                    label: String(localized: "Why"),
                    reason: kind == .codexPlugins
                        ? String(localized: "The administrator limits where plugins can come from, and this marketplace isn't allowed")
                        : String(localized: "The administrator's settings block plugins from skills directories"))
            case .untrusted:
                OffFact(label: String(localized: "Why"), reason: String(localized: "Counts once this folder is trusted"))
            case .contextUnknown:
                OffFact(
                    label: String(localized: "Why"),
                    reason: kind == .codexPlugins
                        ? String(
                            localized:
                                "A configuration file couldn't be read, or this marketplace can't be compared with the sources the administrator allows"
                        )
                        : String(
                            localized:
                                "Terminal and Desktop use different plugin locations in a worktree; the current session's launch method is unknown"
                        ))
            case .shadowed:
                OffFact(label: String(localized: "Why"), reason: String(localized: "Another plugin with the same name takes precedence"))
            case .noSwitch:
                OffFact(
                    label: String(localized: "Why"),
                    reason: kind == .codexPlugins
                        ? String(localized: "It isn't registered in config.toml, so Codex doesn't load it")
                        : String(localized: "It is installed, but no settings file enables it"))
            case .on, .off, .installationUnknown:
                EmptyView()
            }
            if let version = plugin.version {
                FactRow(label: String(localized: "Version")) {
                    Text(verbatim: version)
                        .font(.body.monospaced())
                }
            }
            // Plugins in the skills folder have no marketplace. The core puts a marker there, so don't display it as a
            // marketplace name. The location row already shows where the plugin is.
            if plugin.marketplace != KindSections.skillsDir {
                FactRow(label: String(localized: "Marketplace")) {
                    Text(verbatim: plugin.marketplace)
                        .font(.body.monospaced())
                        .textSelection(.enabled)
                }
            }
            if let folder = plugin.folder {
                FactRow(label: String(localized: "Location")) {
                    PlaceText(path: folder.path, linkTo: folder.linkTo)
                }
            }
            if let record = plugin.record, let file = model.index.files[record.file] {
                FactRow(label: String(localized: "Install record")) {
                    WrittenLink(file: file, lines: record.lines)
                }
            }
            UseFacts(label: String(localized: "Switch"), uses: plugin.switches)
            BringsFacts(plugin: item.id)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
            if let folder = plugin.folder {
                FactRow(label: String(localized: "Folder")) {
                    FolderTreeView(folder: folder)
                }
            }
        }
        FieldListView(fields: plugin.fields, owner: .plugin, tool: tool)
        if kind == .plugins,
            plugin.components.contains(where: { $0.name == "settings" || $0.name == "settings.json" })
        {
            Text("Plugin settings are shown as written. Their loading behavior is unconfirmed.")
                .font(.callout)
                .foregroundStyle(.supportingText)
        }
        FieldListView(fields: plugin.components, owner: .plugin, tool: tool, title: "Plugin components")
    }
}

/// Lists every item on this page supplied by the plugin, grouped by kind. Clicking an item opens it in the detail
/// column. This includes skills, MCP servers, hooks and language servers, even those declared in the plugin manifest or
/// marketplace entry. The report records the source plugin for each item in `Item.plugin`. Disabled plugins have no row
/// because their components haven't been read.
struct BringsFacts: View {
    /// The plugin item's ID.
    let plugin: String
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        let groups = brought
        if !groups.isEmpty {
            FactRow(label: String(localized: "Brings")) {
                ForEach(groups, id: \.kind) { group in
                    VStack(alignment: .leading, spacing: Layout.titleGap) {
                        Text(verbatim: group.kind)
                            .font(.callout)
                            .foregroundStyle(.supportingText)
                        ForEach(group.items, id: \.id) { item in
                            Button {
                                model.openItem(item.id, after: true)
                            } label: {
                                Text(verbatim: item.name)
                                    .font(.body.monospaced())
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                            }
                            .actionLink()
                            .accessibilityIdentifier("brings:\(item.name)")
                        }
                    }
                }
            }
        }
    }

    /// Groups an enabled plugin's items by kind. Sorts kinds and items by name, breaking item ties by ID so the order
    /// stays stable. Returns nothing for a plugin disabled in this scope, even if it is enabled on the tool page.
    private var brought: [(kind: String, items: [Item])] {
        guard case .plugin(let detail) = model.index.items[plugin]?.item.detail, detail.state == .on else {
            return []
        }
        let mine = model.index.items.values.filter { $0.item.plugin == plugin }
        return Dictionary(grouping: mine, by: \.kindName)
            .map { group in
                (kind: group.key, items: group.value.map(\.item).sorted { ($0.name, $0.id) < ($1.name, $1.id) })
            }
            .sorted { $0.kind < $1.kind }
    }
}

/// A language server supplied by a plugin.
struct LanguageServerDetail: View {
    /// The item, named after the server.
    let item: Item
    /// The language server's contents.
    let server: LanguageServer
    /// The file that declares the server.
    let file: FileMeta
    /// The server's tool. Its catalog supplies the field descriptions.
    let tool: ToolId

    /// Shows the language server declaration and its parent component and links to the source.
    var body: some View {
        DetailTitle(name: item.name)
        FactsCard {
            FactRow(label: String(localized: "Starts")) {
                Text(verbatim: server.command)
                    .font(.body.monospaced())
                    .textSelection(.enabled)
            }
            FactRow(label: String(localized: "File types")) {
                TagRow(tags: server.languages.map { RowTag(text: "\($0.extension) → \($0.language)", style: .mono) })
            }
            PlaceFacts(item: item, file: file)
        }
        VerificationHelp(kind: .codeIntelligence, tool: tool)
        FieldListView(fields: server.fields, owner: .languageServer, tool: tool)
    }
}

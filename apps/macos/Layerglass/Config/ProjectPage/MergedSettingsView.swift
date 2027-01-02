// Shows effective settings and the source of each value from the project rules. Selecting a row opens item details,
// where a source link leads to the declaration. Each settings layer also has a button that opens its file directly.

import SwiftUI

/// The settings or configuration files section of the project page.
struct MergedSettingsView: View {
    /// The project's settings kind. Its items include every declaration involved in the merge.
    let kind: Kind
    /// The merged result from the rules.
    let settings: ProjectSettings
    /// The tool that determines how keys are grouped.
    let tool: ToolId
    /// The setup on display.
    let setup: Setup
    @Environment(ConfigurationModel.self) private var model

    /// Lists files involved in the merge first, followed by effective values, exclusions, and entries with unknown
    /// status.
    var body: some View {
        if !settings.layered.isEmpty {
            LayeredFilesRow(layered: settings.layered, items: kind.items)
        }
        KindSectionList(sections: sections)
    }

    /// Lists merged values, keys with no effect, and separate files in that order in one scrollable list.
    private var sections: [ListSection] {
        var result = brokenCards
        if !settings.merged.isEmpty {
            result.append(
                ListSection(
                    id: "\(kind.id).merged",
                    title: settings.unresolved.isEmpty ? tool.name(for: kind.id) : String(localized: "Candidate values"),
                    rows: mergedRows))
        }
        let notCounted = excludedRows(unknown: false)
        if !notCounted.isEmpty {
            result.append(
                ListSection(id: "\(kind.id).notCounted", title: String(localized: "Written, but doesn't count"), rows: notCounted))
        }
        let uncertain = excludedRows(unknown: true)
        if !uncertain.isEmpty {
            result.append(ListSection(id: "\(kind.id).uncertain", title: String(localized: "Unable to confirm"), rows: uncertain))
        }
        result.append(contentsOf: apartCards)
        return result
    }

    /// Groups merged keys according to the documentation, with a subheading for each group.
    private var mergedRows: [ListRow] {
        let items = model.index.items
        var winners: [Item] = []
        var rows: [String: ItemRow] = [:]
        for key in settings.merged {
            guard let winner = items[key.winner]?.item else { continue }
            let all = key.all.compactMap { items[$0]?.item }
            let used = key.how == .combined ? all.filter { !$0.isOverridden } : [winner]
            var row = KindSections.keyRow(winner, tool: tool, index: model.index)
            // Label every contributing source for combined values. When one declaration wins, label its source and
            // strike through the others' values. Show each source label once even if it covers multiple files, such as
            // the administrator's `managed-settings.json` and each file in `managed-settings.d`.
            row.tags = []
            for tag in used.map(\.sourceTag) where !row.tags.contains(tag) {
                row.tags.append(tag)
            }
            if let value = key.value {
                // Validation can change a managed value from what's written in the file. Ordinary cross-file merges
                // already identify each source.
                if winner.source == .managed, key.how == .wins || all.count == 1,
                    let written = winner.value, !written.hasSameContent(as: value)
                {
                    row.tags.append(RowTag(text: String(localized: "Value differs from file"), style: .plain))
                }
                row.value = value.summary
                row.valueMono = !value.shape.isNested
            } else {
                // The tool has its own merge rules, so the core leaves the result unresolved. Show each declaration's
                // value in order.
                row.value = used.compactMap { $0.value?.summary }.joined(separator: " · ")
            }
            if settings.unresolved.isEmpty {
                let lost = all.filter { item in !used.contains { $0.id == item.id } }
                row.lost = lost.compactMap { $0.value?.summary }
            }
            winners.append(winner)
            rows[winner.id] = row
        }
        return KindSections.keyRows(winners, tool: tool) { rows[$0.id] ?? ItemRow(id: $0.id, name: $0.name) }
    }

    /// Dims confirmed exclusions and gives the reason for each. Shows rows with insufficient trust evidence separately
    /// with their original values and reasons.
    private func excludedRows(unknown: Bool) -> [ListRow] {
        let items = model.index.items
        return settings.notCounted.compactMap { excluded in
            guard excluded.reason.isUnknown == unknown, let item = items[excluded.item]?.item else { return nil }
            var row = ItemRow(
                id: item.id, name: item.name, hint: reason(excluded, of: item), tags: [item.sourceTag], mono: true, wide: true,
                off: !unknown)
            row.value = item.value?.summary
            row.valueMono = item.value.map { !$0.shape.isNested } ?? false
            return .item(row)
        }
    }

    /// Why a row doesn't count. For tools whose configuration is read file by file, the item provides a more specific
    /// reason, such as which file overrides it.
    private func reason(_ excluded: ExcludedSetting, of item: Item) -> String {
        guard case .declaration(let fact) = item.detail else {
            return excluded.reason.explanation(key: item.name, global: setup.global)
        }
        return fact.explanation(index: model.index)
            ?? (fact.isUndocumented ? String(localized: "Not in the docs") : fact.reason.label)
    }

    /// Cards for malformed files involved in the merge.
    private var brokenCards: [ListSection] {
        let diagnostics = model.currentDiagnostics
        var broken = settings.layered.map(\.file).filter { file in
            diagnostics.files[file, default: []].contains {
                $0.kind == kind.id && $0.source.item == nil && $0.source.file == file
            }
        }
        for file in settings.unresolved where !broken.contains(file) {
            broken.append(file)
        }
        return cards(broken)
    }

    /// One card per file outside the merge, with custom themes last.
    private var apartCards: [ListSection] {
        let displayed = Set(brokenCards.compactMap { $0.card?.file })
        var sections = cards(settings.apart.filter { !displayed.contains($0) })
        let themes = kind.items.filter { $0.group == .themes }
        if !themes.isEmpty {
            let all = KindSections.settings(
                Kind(id: kind.id, files: [], items: themes, unread: []), tool: tool, setup: setup, index: model.index)
            sections += all
        }
        return sections
    }

    /// Displays files as cards in the same format as the tool page.
    private func cards(_ files: [String]) -> [ListSection] {
        let card = Kind(id: kind.id, files: files, items: kind.items.filter { files.contains($0.file) }, unread: [])
        return KindSections.sections(for: card, tool: tool, setup: setup, index: model.index).filter { $0.card != nil }
    }
}

/// Lists files involved in the merge in descending order of precedence and labels each layer. Clicking a file opens it
/// in full.
private struct LayeredFilesRow: View {
    /// The files involved in the merge.
    let layered: [LayeredFile]
    /// Items in the settings kind used to label each file's layer.
    let items: [Item]
    @Environment(ConfigurationModel.self) private var model

    /// Links to the source of each configuration layer involved in the merge.
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Text("From")
                .foregroundStyle(.supportingText)
            ForEach(layered, id: \.file) { file in
                Button {
                    model.openFile(file.file)
                } label: {
                    HStack(spacing: Layout.tightSpacing) {
                        TagView(tag: items.first { $0.file == file.file }?.sourceTag ?? file.source.tag)
                        Text(verbatim: model.index.files[file.file]?.path ?? "")
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
                .buttonStyle(.plain)
            }
        }
        .font(.callout)
        .revealedByFocus()
    }
}

extension Item {
    /// A declaration with the same name elsewhere overrides this one.
    fileprivate var isOverridden: Bool {
        if case .declaration(let fact) = detail { fact.state == .overridden } else { false }
    }

    /// The value of a key in a configuration file, or `nil` for other items.
    var value: Value? {
        switch detail {
        case .setting(let setting): setting.value
        case .configKey(let key): key.value
        case .declaration(let fact): fact.written
        case .memory, .keybinding, .theme, .skill, .languageServer, .plugin, .outputStyle, .mcpServer, .subagent,
            .workflow, .hook, .memories, .commandRules:
            nil
        }
    }
}

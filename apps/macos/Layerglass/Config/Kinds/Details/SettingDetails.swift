// Supplies setting keys, keyboard shortcuts, themes and Codex configuration items to the detail column. Declaration
// links carry the registered file ID and location so the source window can open the file at the right lines.

import SwiftUI

/// A key in a settings file or global configuration file.
struct SettingDetail: View {
    /// The setting item.
    let item: Item
    /// The key's contents.
    let setting: Setting
    /// The file that declares the key.
    let file: FileMeta
    /// The key's tool. Its catalog supplies the key description.
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Combines the declared value and key description with the conditions under which the setting takes effect, as
    /// determined by project rules.
    var body: some View {
        let sentence = KindSections.settingSentence(setting, tool: tool)
        DetailTitle(name: item.name, mono: true, note: sentence ?? String(localized: "Not in the docs"))
        FactsCard {
            if let excluded = model.excludedSetting(of: item.id) {
                OffFact(
                    label: excluded.isUnknown ? String(localized: "Status unknown") : String(localized: "No effect"),
                    reason: excluded.explanation(key: item.name, global: global))
            } else if let reason = setting.trust.reason {
                OffFact(
                    label: setting.trust.isUnknown ? String(localized: "Status unknown") : String(localized: "No effect"), reason: reason)
            } else if !setting.onlyIn.isEmpty {
                OffFact(
                    label: String(localized: "Belongs in"),
                    reason: setting.onlyIn.map { $0.label(global: global) }.joined(separator: " / "))
            }
            KeyFacts(item: item, value: setting.value, file: file)
            UseFacts(label: String(localized: "Picks"), uses: setting.uses.filter { $0.how == .select })
            UseFacts(label: String(localized: "Holds"), uses: setting.uses.filter { $0.how == .has })
            UseFacts(
                label: String(localized: "Files it names"),
                uses: setting.uses.filter { ($0.how == .run || $0.how == .argument) || $0.how == .credential })
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        RunFileCard(uses: setting.uses)
    }

    /// The global configuration file for this setup, shown under "Belongs in".
    private var global: String {
        model.report?.tools.compactMap(model.shownSetup(of:)).first { $0.files.contains { $0.file == file.id } }?
            .global ?? ""
    }
}

/// A keybinding in `keybindings.json`. Shows its action alongside the description from the keyboard shortcuts page and
/// the context in which it applies.
struct KeybindingDetail: View {
    /// The item, named after the key combination.
    let item: Item
    /// The keybinding's contents.
    let binding: Keybinding
    /// The file that declares the keybinding.
    let file: FileMeta

    /// Shows the key combination, context and corresponding action along with the declaration location.
    var body: some View {
        DetailTitle(name: item.name, mono: true, note: binding.action.flatMap(CatalogText.keybindingAction))
        FactsCard {
            FactRow(label: String(localized: "Action")) {
                if let action = binding.action {
                    Text(verbatim: action)
                        .font(.body.monospaced())
                } else {
                    Text("Unbound")
                }
            }
            FactRow(label: String(localized: "Where")) {
                Text(verbatim: binding.context)
                    .font(.body.monospaced())
                if let note = CatalogText.keybindingContext(binding.context) {
                    Text(verbatim: note)
                        .foregroundStyle(.supportingText)
                }
            }
            PlaceFacts(item: item, file: file)
        }
    }
}

/// A custom theme in `themes/`. Shows its name, the preset it starts from and the colors it changes, followed by the
/// full text.
struct ThemeDetail: View {
    /// The item, named after the theme's identifier.
    let item: Item
    /// The theme's contents.
    let theme: Theme
    /// The theme file.
    let file: FileMeta

    var body: some View {
        DetailTitle(name: item.name, mono: true)
        FactsCard {
            PlaceFacts(item: item, file: file)
            if let label = theme.label {
                FactRow(label: String(localized: "Name")) {
                    Text(verbatim: label)
                }
            }
            if let base = theme.base {
                FactRow(label: String(localized: "Starts from")) {
                    Text(verbatim: base)
                        .font(.body.monospaced())
                }
            }
            if !theme.overrides.isEmpty {
                FactRow(label: String(localized: "Colours changed")) {
                    TagRow(tags: theme.overrides.map { RowTag(text: $0, style: .mono) })
                }
            }
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        FileTextCard(file: file)
    }
}

/// A key in a Codex configuration file. Shows its description from the configuration reference, its value and its line
/// number. If the key appears in a project but has no effect there, explains why.
struct ConfigKeyDetail: View {
    /// The item, named after the key as written in the file.
    let item: Item
    /// The key's contents.
    let key: ConfigKey
    /// The file that declares the key.
    let file: FileMeta
    /// The key's tool. Its catalog supplies the key description.
    let tool: ToolId

    /// Looks up the description in the Codex key's configuration domain and shows the value and source.
    var body: some View {
        let sentence = KindSections.keySentence(item.name, key: key, tool: tool)
        // A table is documented if the configuration reference lists keys beneath it, even when the table itself has no
        // description.
        let note = sentence ?? (key.documentedBelow ? nil : String(localized: "Not in the docs"))
        DetailTitle(name: item.name, mono: true, note: note)
        FactsCard {
            if let ignored = key.ignored {
                OffFact(label: String(localized: "No effect"), reason: ignored.reason(key: item.name))
            }
            KeyFacts(item: item, value: key.value, file: file)
            UseFacts(label: String(localized: "Picks"), uses: key.uses.filter { $0.how == .select })
            UseFacts(label: String(localized: "Holds"), uses: key.uses.filter { $0.how == .has })
            UseFacts(label: String(localized: "Files it names"), uses: key.uses.filter { ($0.how == .run || $0.how == .argument) })
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        RunFileCard(uses: key.uses)
    }
}

// Gets the effective value of a key and the source of each node from ProjectData.merged. The detail view uses them to
// show overrides and link to the declarations that contributed to the result.

import SwiftUI

/// A key's value, how it relates to other declarations, and where it's written.
struct KeyFacts: View {
    /// The item for this key.
    let item: Item
    /// The value written in this file.
    let value: Value
    /// The file that declares the key.
    let file: FileMeta
    @Environment(ConfigurationModel.self) private var model

    /// Gives each comparison group a full row so deeply nested values have room and VoiceOver can distinguish the label
    /// from the leaves. If only the value is wrapped and it has a single leaf, the system merges the wrapper into that
    /// leaf. VoiceOver then can't distinguish two fields with the same name.
    private func comparison(_ value: Value, label: String, identifier: String) -> some View {
        VStack(alignment: .leading, spacing: Layout.titleGap) {
            Text(verbatim: label)
                .foregroundStyle(.supportingText)
            ValueView(value: value, quoteString: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }

    /// Uses project rules to show the current value, conditions that remain unconfirmed, and sources of overrides.
    var body: some View {
        let merged = model.mergedKey(of: item.id)
        let candidate = model.configurationIsUnresolved
        if let effective = merged?.value, !value.hasSameContent(as: effective) {
            comparison(
                effective, label: candidate ? String(localized: "Candidate value") : String(localized: "Effective value"),
                identifier: "setting-value:effective")
            comparison(value, label: String(localized: "Value in file"), identifier: "setting-value:written")
        } else if model.excludedSetting(of: item.id) != nil {
            FactRow(label: String(localized: "Value in file")) {
                ValueView(value: value, quoteString: true)
            }
        } else {
            FactRow(label: candidate && merged != nil ? String(localized: "Candidate value") : String(localized: "Value")) {
                ValueView(value: merged?.value ?? value)
            }
        }
        if let merged, merged.all.count > 1 {
            let parts = merged.all.compactMap { model.index.items[$0]?.item }
            let winner = parts.first { $0.id == merged.winner }
            let counts = item.id == merged.winner
            if !candidate, merged.how == .wins {
                // For the effective declaration, show what it overrides. For an overridden declaration, show what
                // overrides it.
                let others = counts ? parts.filter { $0.id != merged.winner } : [winner].compactMap { $0 }
                FactRow(label: counts ? String(localized: "Overrides") : String(localized: "Overridden by")) {
                    ForEach(others, id: \.id) { other in
                        HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                            TagView(tag: other.source.tag)
                            if counts, let lost = other.value {
                                Text(verbatim: lost.summary)
                                    .font(.body.monospaced())
                                    .strikethrough()
                                    .foregroundStyle(.supportingText)
                            }
                        }
                    }
                }
            }
            FactRow(label: String(localized: "Written in")) {
                ForEach(parts, id: \.id) { part in
                    if let meta = model.index.files[part.file], let lines = part.lines {
                        HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                            TagView(tag: part.source.tag)
                            WrittenLink(file: meta, lines: lines)
                        }
                    }
                }
            }
        } else {
            PlaceFacts(item: item, file: file)
        }
    }
}

extension ConfigurationModel {
    /// When an enabled source can't be read, the detail view can show only a provisional merge result.
    var configurationIsUnresolved: Bool {
        guard case .project(let project) = navigation.current else { return false }
        return projectData(for: project)?.settings?.unresolved.isEmpty == false
    }

    /// The merged key containing item `id` on the project page, or `nil` off that page or for an item other than a
    /// settings key.
    func mergedKey(of id: String) -> MergedKey? {
        guard case .project(let project) = navigation.current else { return nil }
        return projectData(for: project)?.merged[id]
    }

    /// Why a raw project row was excluded from effective settings. Rows on the tool page and rows included in the merge
    /// have no exclusion reason.
    func excludedSetting(of id: String) -> SettingExclusion? {
        guard case .project(let project) = navigation.current else { return nil }
        return projectData(for: project)?.settings?.notCounted.first { $0.item == id }?.reason
    }
}

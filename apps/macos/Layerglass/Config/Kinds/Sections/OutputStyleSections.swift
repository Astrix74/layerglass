// Groups output styles and workflows by source and uses descriptions from the front matter. The kind list marks the
// current output style according to the snapshot's selection state.

import Foundation

extension KindSections {
    /// Groups output styles by source. Marks the style selected by `outputStyle` in settings or required by a plugin as
    /// "In use".
    static func outputStyles(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let places = SourcePlaces(
            managed: "\(Places.claudeManaged)/.claude/output-styles", user: "\(setup.home)/output-styles",
            project: [".claude/output-styles"])
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            guard case .outputStyle(let style) = item.detail else { return ItemRow(id: item.id, name: item.name) }
            let tags = style.inUse ? [RowTag(text: String(localized: "In use"), style: .on)] : []
            return ItemRow(id: item.id, name: item.name, hint: style.description ?? "", tags: tags)
        }
    }

    /// Groups saved dynamic workflows by source and shows `meta.description` in each row.
    static func workflows(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let places = SourcePlaces(user: "\(setup.home)/workflows", project: [".claude/workflows"])
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            let description = if case .workflow(let flow) = item.detail { flow.description } else { String?.none }
            return ItemRow(id: item.id, name: item.name, hint: description ?? "")
        }
    }
}

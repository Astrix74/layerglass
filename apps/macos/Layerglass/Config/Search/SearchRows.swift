// Turns results ranked by the core into search panel rows. Looks up current locations by result ID and highlights
// matches in names. The enclosing SearchPalette manages selection and opening results.

import SwiftUI

/// A single-line search result with an icon, a name with matches highlighted, a gray location, and the tool's logo at
/// the far right.
struct ResultLine: View {
    /// The result for this row.
    let result: SearchResult
    /// Whether this row is selected. Selected rows use white text throughout on the accent color.
    let selected: Bool
    @Environment(ConfigurationModel.self) private var model

    /// Combines the result type, match location, and summary in one row.
    var body: some View {
        HStack(spacing: Layout.searchRowPadding) {
            lead
                .frame(width: Layout.searchIconWidth)
                .foregroundStyle(selected ? Color.white : Color.secondary)
            HStack(alignment: .firstTextBaseline, spacing: Layout.searchRowPadding) {
                // Prefix hook titles with the event so hooks that run the same command are distinguishable.
                if let event = model.hookEvent(of: result) {
                    Text(verbatim: event)
                        .font(.body.weight(.medium))
                        .foregroundStyle(selected ? Color.white : Color.primary)
                        .lineLimit(1)
                        .layoutPriority(2)
                }
                Text(Marked.title(result.title, hits: result.hits, selected: selected))
                    // Use a monospaced font for a source line, just as in the file.
                    .font(
                        result.found == .line || model.hookEvent(of: result) != nil
                            ? .callout.monospaced() : .body.weight(.medium)
                    )
                    .foregroundStyle(selected ? Color.white : Color.primary)
                    .lineLimit(1)
                    // When space is tight, truncate the trailing gray text first. For hooks, truncate the long command
                    // first to keep the trailing text intact. A file line and its path can both be long, so split the
                    // space evenly.
                    .layoutPriority(result.found == .line || model.hookEvent(of: result) != nil ? 0 : 1)
                Text(verbatim: model.subtitle(of: result))
                    .font(.callout)
                    .layoutPriority(model.hookEvent(of: result) == nil ? 0 : 1)
                    .foregroundStyle(
                        selected
                            ? AnyShapeStyle(.white.opacity(Layout.searchSelectedSubtitle)) : AnyShapeStyle(.supportingText)
                    )
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer(minLength: 0)
            // Skip the trailing logo on tool rows because they already start with it. For other results, the logo may
            // be the only distinction between identically named items in different tools, so have VoiceOver announce
            // the tool name.
            if result.found != .tool {
                ToolBadge(tool: result.tool, size: Layout.sidebarBadgeSize, label: result.tool.name)
            }
        }
    }

    /// Uses the tool logo for tools, a folder for projects, a file for files and matching lines, and the kind icon for
    /// items and kinds.
    @ViewBuilder private var lead: some View {
        switch result.found {
        case .tool:
            ToolBadge(tool: result.tool, size: Layout.sidebarBadgeSize)
        case .project:
            Image(systemName: Page.projectSymbol)
        case .file, .line:
            Image(systemName: "doc")
        case .item, .kind:
            Image(systemName: result.kind?.symbol ?? "doc")
        }
    }
}

/// A recently opened page's icon and name in search.
struct PageLine: View {
    /// The page this row represents.
    let page: Page
    /// Whether this row is selected.
    let selected: Bool
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        HStack(spacing: Layout.searchRowPadding) {
            Group {
                switch page {
                case .overview: Image(systemName: Page.overviewSymbol)
                case .tool(let tool): ToolBadge(tool: tool, size: Layout.sidebarBadgeSize)
                case .project: Image(systemName: Page.projectSymbol)
                }
            }
            .frame(width: Layout.searchIconWidth)
            .foregroundStyle(selected ? Color.white : Color.secondary)
            Text(verbatim: model.title(of: page))
                .font(.body.weight(.medium))
                .foregroundStyle(selected ? Color.white : Color.primary)
                .lineLimit(1)
        }
    }
}

/// Highlights matches in a title with a background color.
enum Marked {
    /// Highlights matching ranges in `text`. Offsets in `hits` count UTF-16 units as in the core. Ignores portions
    /// beyond the title. When `selected` is true, uses white highlights against the row's accent color.
    static func title(_ text: String, hits: [Hit], selected: Bool = false) -> AttributedString {
        let mark =
            selected
            ? Color.white.opacity(Layout.searchSelectedMarkTint) : Color.accentText.opacity(Layout.searchMarkTint)
        var out = AttributedString(text)
        let utf16 = text.utf16
        for hit in hits {
            let start = min(Int(hit.start), utf16.count)
            let end = min(Int(hit.end), utf16.count)
            guard start < end else { continue }
            let from = utf16.index(utf16.startIndex, offsetBy: start)
            let to = utf16.index(utf16.startIndex, offsetBy: end)
            // Skip a range that can't be converted because a boundary splits a character. The core supplies whole
            // characters, so this shouldn't occur.
            guard let range = Range(from..<to, in: out) else { continue }
            out[range].backgroundColor = mark
        }
        return out
    }
}

extension GroupLabel {
    var title: String {
        switch self {
        case .best: String(localized: "Best match")
        case .project: String(localized: "Projects")
        case .item: String(localized: "Configuration")
        case .kind: String(localized: "Kinds")
        case .file: String(localized: "Files")
        case .line: String(localized: "Text in files")
        case .tool: String(localized: "Tools")
        }
    }
}

extension ConfigurationModel {
    /// The gray location after a result name. Items show their kind and source, plus the project for project-specific
    /// items. Files show the path and matching lines add the line number. Projects show the folder, kinds identify
    /// their tool, and tools show "Tool".
    func subtitle(of result: SearchResult) -> String {
        switch result.found {
        case .item:
            let source = searchItem(result).map { SourceGroups.sourceName($0, index: index) }
            // As elsewhere, include the parent folder when another project's folder has the same name.
            let project = result.project.flatMap { id in projectRow(id).map { _ in title(of: .project(id)) } }
            return ([result.kind.map(result.tool.name(for:)), project, source] as [String?]).compactMap(\.self).joined(separator: " · ")
        case .file:
            return result.file.flatMap { baseIndex.files[$0]?.path } ?? ""
        case .line:
            // All skill files are named SKILL.md, so show the path to distinguish them.
            let path = result.file.flatMap { baseIndex.files[$0]?.path } ?? ""
            return String(localized: "\(path) · line \(Int(result.line ?? 0))")
        case .project:
            return result.project.flatMap { projectRow($0)?.path } ?? ""
        case .kind:
            return String(localized: "A kind of configuration in \(result.tool.name)")
        case .tool:
            return String(localized: "Tool")
        }
    }

    /// The event a hook handles, with its `matcher` if present, or `nil` for other results.
    func hookEvent(of result: SearchResult) -> String? {
        guard result.found == .item else { return nil }
        return searchItem(result)?.hookAction?.place
    }

    /// Looks up the result's item in the tool page report first, then in the relevant project for project-specific
    /// items. Returns `nil` if the item can't be found.
    private func searchItem(_ result: SearchResult) -> Item? {
        guard let id = result.item else { return nil }
        if let project = result.project {
            return projectData(for: project)?.index.items[id]?.item
        }
        return baseIndex.items[id]?.item
    }
}

// Lays out labels and values consistently in item details. Each item supplies its location, declaration line, and
// parent plugin. Source buttons pass registered IDs to window navigation.

import SwiftUI

/// Shows a file or folder path users can select and copy, with the final target below it for a symbolic link. Long
/// target paths, such as paths inside an app, take up at most two lines. Truncation in the middle keeps both ends
/// visible. Hovering shows the full path.
struct PlaceText: View {
    /// The displayed path.
    let path: String
    /// The symbolic link's final target, or `nil` for a path that isn't a symbolic link.
    let linkTo: String?
    /// The window state used to check whether the containing directory is reached through a symbolic link.
    @Environment(ConfigurationModel.self) private var model

    /// Shows the path processed by the core as selectable text. If the directory is a symbolic link but the item itself
    /// isn't, also shows the actual location.
    var body: some View {
        Text(verbatim: path)
            .textSelection(.enabled)
        if let target = linkTo ?? model.index.realPlace(path) {
            Label {
                Text(linkTo == nil ? "Actual location: \(target)" : "Symlink to \(target)")
                    .lineLimit(2)
                    .truncationMode(.middle)
            } icon: {
                Image(systemName: "link")
            }
            .font(.callout)
            .foregroundStyle(.supportingText)
            .help(target)
        }
    }
}

/// A link like "settings.json, line 22" that opens the whole file in the detail column with the relevant lines
/// highlighted.
struct WrittenLink: View {
    /// The file the link opens.
    let file: FileMeta
    /// The lines the declaration spans.
    let lines: Lines
    @Environment(ConfigurationModel.self) private var model

    /// Passes the registered file, line range, and expected revision to the detail navigator.
    var body: some View {
        Button {
            model.openFile(file.id, lines: lines.from...lines.to, expectedRevision: file.revision, after: true)
        } label: {
            Label {
                Text(verbatim: text)
            } icon: {
                Image(systemName: "doc")
            }
        }
        .actionLink()
        .help(file.path)
    }

    /// Uses actual line numbers for text on disk and explicitly labels decoded line numbers for plists and system
    /// preferences.
    private var text: String {
        if file.origin.hasDecodedLines {
            return lines.from == lines.to
                ? String(localized: "\(file.name), decoded line \(lines.from)")
                : String(localized: "\(file.name), decoded lines \(lines.from)–\(lines.to)")
        }
        return lines.from == lines.to
            ? String(localized: "\(file.name), line \(lines.from)")
            : String(localized: "\(file.name), lines \(lines.from)–\(lines.to)")
    }
}

/// Shows the item's location if it has its own file or a link like "X, line N" if it's part of a larger file. Names the
/// plugin if one supplied the item.
struct PlaceFacts: View {
    /// The item these facts describe.
    let item: Item
    /// The item's file.
    let file: FileMeta
    @Environment(ConfigurationModel.self) private var model

    /// Shows the source location and links to the original text when declaration lines are available.
    var body: some View {
        if let lines = item.lines {
            FactRow(label: String(localized: "Written in")) {
                WrittenLink(file: file, lines: lines)
            }
        } else {
            FactRow(label: String(localized: "Location")) {
                PlaceText(path: file.path, linkTo: file.linkTo)
            }
        }
        PluginFact(item: item)
    }
}

/// Shows the name and version of the plugin that supplied the item. Clicking opens the plugin. Shows nothing for items
/// without a plugin.
struct PluginFact: View {
    /// The item supplied by the plugin.
    let item: Item
    @Environment(ConfigurationModel.self) private var model

    /// Uses the item's plugin ID to link back to the plugin details.
    var body: some View {
        if let plugin = item.plugin, let placed = model.index.items[plugin] {
            FactRow(label: String(localized: "Plugin")) {
                Button {
                    model.openItem(plugin, after: true)
                } label: {
                    Text(
                        verbatim: model.index.plugin(plugin).map { [$0.name, $0.version].compactMap { $0 } }?
                            .joined(separator: " ") ?? placed.item.name)
                }
                .actionLink()
            }
        }
    }
}

/// An orange sentence on the facts card explaining why the item has no effect, doesn't run, or doesn't load.
struct OffFact: View {
    /// The label on the left, such as "No effect".
    let label: String
    /// The reason for the status.
    let reason: String

    /// Uses the reason supplied by the rules to explain why this configuration currently has no effect.
    var body: some View {
        FactRow(label: label) {
            Text(verbatim: reason)
                .foregroundStyle(.orange)
        }
    }
}

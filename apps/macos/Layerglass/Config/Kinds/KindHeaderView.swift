// Headers for kind pages and Source files. A kind header can offer a setup switcher and a help popover with the kind
// description and documentation links.

import SwiftUI

/// A kind's title, description and documentation links.
struct KindHeaderView: View {
    /// The kind this header describes.
    let kind: KindId
    /// The tool whose catalog supplies the kind's name and description.
    let tool: ToolId
    /// The setup currently on display. Showing it beside the title keeps conclusions for different setups distinct.
    let directory: (tool: Tool, setup: Setup)?
    @State private var helping = false

    /// Shows the kind name and a help button that opens a short description and links to the official documentation.
    var body: some View {
        let name = tool.name(for: kind)
        PageHeading(title: name, symbol: kind.symbol) {
            if let directory {
                SetupMenu(tool: directory.tool, setup: directory.setup)
            }
            if let info = tool.info(for: kind) {
                Button {
                    helping.toggle()
                } label: {
                    Label("About \(name)", systemImage: "questionmark.circle")
                }
                .buttonStyle(.plain)
                .labelStyle(.iconOnly)
                .help("About \(name)")
                .accessibilityIdentifier("kind:about")
                .popover(isPresented: $helping) {
                    KindAboutView(info: info)
                }
            }
        }
    }
}

/// The help popover explains the rules briefly, describes how to verify them in the original tool and ends with links
/// to the official documentation. Its height fits the content.
private struct KindAboutView: View {
    /// The catalog entry for this kind in this tool.
    let info: KindInfo

    /// Each sentence opens the corresponding section of the official documentation when clicked.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.cardPadding) {
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                ForEach(Array(info.facts.enumerated()), id: \.offset) { _, fact in
                    FactLine(fact: fact)
                }
            }
            if let verify = info.verify {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    Text("Verify in the original tool")
                        .font(.headline)
                    FactLine(fact: verify)
                        .accessibilityIdentifier("kind:verification")
                }
            }
            DocsLink(url: info.docs.current) {
                Label("Official docs", systemImage: "arrow.up.right.square")
            }
        }
        .padding(Layout.cardPadding)
        .frame(width: Layout.panelMinWidth, alignment: .leading)
    }
}

/// The Source files heading. Provides official configuration guidance for the current tool and reminds users that login
/// files are masked by default.
struct AllFilesHeaderView: View {
    /// The tool this heading describes.
    let tool: ToolId

    /// Explains how to browse sources by directory and links to the tool's official documentation.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            PageHeading(title: String(localized: "Source files"), symbol: KindTab.allFiles.symbol) {
                if let docs = tool.allFilesDocs {
                    DocsLink(url: docs) {
                        Label("Official docs", systemImage: "arrow.up.right.square")
                    }
                    .font(.callout)
                }
            }
            Text(
                "Configuration sources are grouped by folder. Login files open with their contents masked."
            )
            .font(.callout)
            .foregroundStyle(.supportingText)
            .frame(maxWidth: Layout.readableWidth, alignment: .leading)
        }
    }
}

/// One sentence describing a kind, with a small arrow immediately after the last character. The entire sentence opens
/// the relevant section of the official documentation. The arrow wraps with the text so it never sits alone on the
/// right.
private struct FactLine: View {
    /// The description and its link.
    let fact: Fact

    /// Combines the source description and its official link into one clickable item.
    var body: some View {
        DocsLink(url: fact.link.current, quiet: true) {
            // Combine the sentence and arrow into a single text value so the arrow follows the last character.
            // Interpolating `Text` into `Text` still produces `Text`.
            Text("\(Text(verbatim: fact.text.current)) \(arrow)")
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityHint(Text("Official docs"))
    }

    /// A small accent-colored arrow at the end of the sentence signals that it's clickable.
    private var arrow: Text {
        Text(Image(systemName: "arrow.up.right"))
            .font(.caption)
            .foregroundStyle(Color.accentText)
    }
}

/// Explains that this setup has no items of the kind and where to put them to make them appear.
struct EmptyKindView: View {
    /// The kind's name.
    let name: String
    /// Where to put items so they appear, or a short description of the kind itself.
    let hint: EmptyHint

    /// Shows the location the tool expects or a description of the kind.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            Text("No \(name) in this setup")
                .font(.headline)
            switch hint {
            case .place(let place):
                Text("Put one in \(place) and it shows here")
                    .foregroundStyle(.supportingText)
            case .note(let note):
                Text(verbatim: note)
                    .foregroundStyle(.supportingText)
            }
        }
        .padding(.vertical, Layout.tightSpacing)
    }
}

// The workspace overview and data shared by Overview, Health, and Sharing. Kinds, diagnostics, and file identities all
// come from the current snapshot.
import SwiftUI

extension ConfigurationModel {
    var projectID: String? {
        windowNavigation.project
    }

    /// Gives the sidebar and Health page the same check for unread sources and settings that can't be merged.
    func incomplete(_ kind: Kind, for tool: ToolId) -> Bool {
        diagnostics(for: tool).incomplete.contains(kind.id)
    }

    /// An empty diagnostic list can't count as a passing check when the read is incomplete.
    func incompleteKinds(for tool: ToolId) -> [Kind] {
        let kinds = projectID == nil ? self.tool(tool).flatMap(pageSetup(of:))?.kinds ?? [] : visibleKinds
        return diagnostics(for: tool).unexplained(in: kinds)
    }

    /// Keeps sharing relationships from This Mac out of a project that's still loading.
    var visibleSources: [SharedSource] {
        if let projectID { return projectData(for: projectID)?.sources ?? [] }
        return currentSidebar?.sources ?? []
    }
}

/// Limits Overview, Health, and Sharing to the selected tool and scope.
struct ScopeOverview: View {
    let tool: ToolId
    let tab: KindTab
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        switch tab {
        case .health: HealthPage(tool: tool)
        case .shared: SharedPage()
        default:
            ScopeSummary(
                tool: tool, diagnostics: model.diagnostics(for: tool),
                kinds: model.visibleKinds, sources: model.visibleSources)
        }
    }
}

/// Two cards in Overview. Health lists the most important issues and Sharing lists files shared by multiple tools. Each
/// title row opens the full page.
struct ScopeSummary: View {
    /// The maximum rows per card. The full page shows the rest.
    private static let shown = 3
    let tool: ToolId
    private let diagnostics: DiagnosticIndex
    /// Kinds whose checks are incomplete for reasons missing from the issue list.
    private let incomplete: [Kind]
    private let sources: [SharedSource]
    @Environment(ConfigurationModel.self) private var model

    /// This Mac and each project supply their own kinds and diagnostics so switching pages never reads another scope's
    /// data from navigation state.
    init(tool: ToolId, diagnostics: DiagnosticIndex, kinds: [Kind], sources: [SharedSource]) {
        self.tool = tool
        self.diagnostics = diagnostics
        incomplete = diagnostics.unexplained(in: kinds)
        self.sources = sources
    }

    var body: some View {
        health
        sharing
    }

    /// Lists confirmed issues before unconfirmed ones. Clicking an issue opens the affected location in the detail
    /// column.
    private var health: some View {
        let issues = diagnostics.all
        let urgent = diagnostics.urgent(Self.shown)
        return Card {
            Button {
                model.choose(.health, of: tool)
            } label: {
                title("Health", symbol: KindTab.health.symbol) {
                    if issues.isEmpty && !incomplete.isEmpty {
                        Text("Check incomplete")
                    } else if issues.isEmpty {
                        Text("No issues found in checked sources")
                    } else {
                        Text("\(issues.count) findings")
                    }
                }
            }.buttonStyle(.plain).clickableRow().accessibilityIdentifier("overview:health:\(tool)")
            ForEach(urgent, id: \.id) { HealthRow(issue: $0, tool: tool, identifier: "overview:issue") }
            UncheckedKinds(kinds: Array(incomplete.prefix(Self.shown - urgent.count)), tool: tool)
        }
    }

    /// Lists each shared file by name with the tools that read it.
    private var sharing: some View {
        Card {
            Button {
                model.choose(.shared, of: tool)
            } label: {
                VStack(alignment: .leading, spacing: 0) {
                    title("Sharing", symbol: KindTab.shared.symbol) {
                        if sources.isEmpty {
                            Text("No file here is shared by several tools")
                        } else {
                            Text("\(sources.count) common files")
                        }
                    }
                    ForEach(sources.prefix(Self.shown), id: \.real) { SharedFileLine(source: $0) }
                }
                .contentShape(Rectangle())
            }.buttonStyle(.plain).clickableRow().accessibilityIdentifier("overview:shared:\(tool)")
        }
    }

    /// The card's first row reserves a fixed width for the icon so names align. The result and an arrow indicating
    /// navigation appear on the right.
    private func title(_ name: LocalizedStringKey, symbol: String, @ViewBuilder result: () -> some View) -> some View {
        let result = result()
        return CardRow {
            HStack(spacing: Layout.rowSpacing) {
                Image(systemName: symbol).frame(width: Layout.sidebarBadgeSize).accessibilityHidden(true)
                Text(name).fontWeight(.medium)
                Spacer()
                result.foregroundStyle(.supportingText)
                ForwardArrow()
            }
        }
        .contentShape(Rectangle())
    }
}

/// A shared file in Overview with its name on the left and the tools that read it on the right.
private struct SharedFileLine: View {
    let source: SharedSource
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        let tools = ToolId.supported.filter { tool in source.entries.contains { $0.tool == tool } }
        CardRow {
            HStack(spacing: Layout.rowSpacing) {
                Text(verbatim: model.name(of: source)).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: Layout.rowSpacing)
                ForEach(tools, id: \.self) { tool in
                    HStack(spacing: Layout.tightSpacing) {
                        ToolBadge(tool: tool, size: Layout.miniBadgeSize, label: tool.name).accessibilityHidden(true)
                        Text(verbatim: tool.name).font(.callout).foregroundStyle(.supportingText)
                    }
                }
            }
            // Align the file name with the title text after the icon.
            .padding(.leading, Layout.sidebarBadgeSize + Layout.rowSpacing)
        }
    }
}

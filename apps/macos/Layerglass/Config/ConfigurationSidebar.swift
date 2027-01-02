// The Configuration sidebar lists Overview, Health, Sharing, the current tool's kinds and Source files. Projects are
// selected only in the toolbar so a long project list can't crowd out the kinds.
import SwiftUI

extension ConfigurationModel {
    /// The native list reads and changes navigation through one binding. A project with no available tools yet doesn't
    /// inherit kinds or selections from This Mac.
    var sidebarSelection: KindTab? {
        get {
            guard configurationExpanded, currentTool != nil else { return nil }
            return navigation.location.selection(in: visibleKinds)
        }
        set {
            guard configurationExpanded, let tab = newValue, let tool = currentTool else { return }
            choose(tab, of: tool)
        }
    }
}

/// Each row depends only on the kind, count and diagnostic status. The native list updates selection and keyboard focus
/// independently.
private struct SidebarCategory: View, Identifiable, Equatable {
    /// A stable page or kind ID within one tool.
    let id: KindTab
    /// This tool's name for the kind. The interface supplies titles for other pages.
    var name = ""
    /// Overview and Source files have no count. Health and Sharing omit zero counts.
    var count: Int?
    /// Shows a question mark in place of the count when the check is incomplete.
    var incomplete = false
    /// Shows a warning when an issue needs the user's attention.
    var issues = false

    /// Resolves the localized title only when the row's content changes.
    private var title: Text {
        switch id {
        case .summary: Text("Overview")
        case .health: Text("Health")
        case .shared: Text("Sharing")
        case .allFiles: Text("Source files")
        case .kind: Text(verbatim: name)
        }
    }

    /// VoiceOver explains the purpose of the instructions file before reading its name.
    private var spokenTitle: Text {
        guard case let .kind(kind) = id, kind == .claudeMd || kind == .codexInstructions else { return title }
        return Text("Instructions, \(name)")
    }

    /// Keeps VoiceOver focused on the name and reads the count as its value. Skips the icon and the visual column on
    /// the right to avoid repetition.
    var body: some View {
        let identifier = if case let .kind(kind) = id { String(describing: kind) } else { String(describing: id) }
        return SidebarRow(
            symbol: id.symbol, title: title, identifier: "kind:\(identifier)",
            count: incomplete ? nil : count, spokenTitle: spokenTitle,
            spokenValue: incomplete ? Text("Check incomplete") : nil
        ) {
            if issues { IssueMark() }
        } status: {
            if incomplete {
                Image(systemName: "questionmark.circle").foregroundStyle(.supportingText).help("Check incomplete")
            }
        }
    }
}

/// The triangle next to a kind with issues. Selected rows use the accent color as their background, so the triangle
/// turns white where orange would be hard to see.
private struct IssueMark: View {
    @Environment(\.backgroundProminence) private var prominence

    var body: some View {
        Image(systemName: "exclamationmark.triangle.fill")
            .foregroundStyle(prominence == .increased ? Color.white : .orange)
            .accessibilityLabel("Configuration issues")
    }
}

/// The current tool's rows share a report with the page. The window manages group headings and expansion.
struct ConfigurationSidebar: View {
    /// Lists no rows once the module stops.
    let module: ConfigurationModule

    /// The window uses module IDs to distinguish rows from different modules.
    private func item(_ tab: KindTab) -> SidebarItem { SidebarItem(module: module.id, page: tab) }

    /// Each row supplies its tag directly to the system list. Wrapping the entire group in a custom row would prevent
    /// native selection from recognizing kinds.
    var body: some View {
        if let model = module.model {
            let tool = model.currentTool
            let project = model.projectID.flatMap { model.projectData(for: $0) }
            let shared = model.visibleSources.count
            let diagnostics = tool.map(model.diagnostics(for:)) ?? DiagnosticIndex()
            let issues = diagnostics.all.count
            let categories =
                tool.map { tool in
                    model.visibleKinds.map { kind in
                        SidebarCategory(
                            id: .kind(kind.id), name: tool.name(for: kind.id),
                            count: project.map { model.projectCount(of: kind, in: $0) } ?? kind.items.count,
                            incomplete: model.incomplete(kind, for: tool), issues: diagnostics.attention.contains(kind.id))
                    }
                } ?? []
            SidebarCategory(id: .summary).equatable().tag(item(.summary))
            if tool != nil, !categories.isEmpty {
                SidebarCategory(id: .health, count: issues == 0 ? nil : issues)
                    .equatable().tag(item(.health))
                SidebarCategory(id: .shared, count: shared == 0 ? nil : shared)
                    .equatable().tag(item(.shared))
                // Two tools can reuse the native row at the same position. Selection and VoiceOver still use the actual
                // kind ID. Kinds have no state in the row itself. The count, title and diagnostics arrive as values and
                // update together when the tool changes.
                ForEach(categories.indices, id: \.self) { index in
                    let row = categories[index]
                    row.equatable().tag(item(row.id))
                }
                SidebarCategory(id: .allFiles)
                    .equatable().tag(item(.allFiles))
            }
        }
    }
}

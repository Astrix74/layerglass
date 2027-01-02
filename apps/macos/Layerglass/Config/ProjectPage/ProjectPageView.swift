// Loads project data for the current tool and setups. The selected kind determines which results to display. The page
// shows effective settings, declarations and diagnostics and passes selections to detail navigation.

import SwiftUI

/// The project page.
struct ProjectPageView: View {
    /// The ID of the project selected in the toolbar.
    let projectID: String
    @Environment(ConfigurationModel.self) private var model

    /// Loads configuration for the current project and tool, keeping the loading state consistent with the current
    /// selection.
    var body: some View {
        Group {
            if let row = model.projectRow(projectID), let toolID = model.projectTool(projectID),
                let tool = model.tool(toolID), let setup = model.shownSetup(of: tool)
            {
                if let data = model.projectData(for: projectID) {
                    let tab = model.navigation.location.selection(in: data.kinds)
                    KindPane(tool: toolID, setup: setup, kinds: data.kinds, tab: tab, project: (data, row.path)) {
                        if tab == .summary { ProjectHeaderView(row: row, tool: toolID) }
                        ProjectNotices(row: row, tool: toolID, waitsForTrust: data.waitsForTrust)
                        if data.settings?.unresolved.isEmpty == false {
                            NoteView(text: String(localized: "An active configuration file could not be read"))
                        }
                    }
                } else {
                    // Keep the Overview header visible during calculation and on failure so switching tools doesn't
                    // briefly replace the whole page with a spinner.
                    VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                        if model.navigation.location.tab ?? .summary == .summary {
                            ProjectHeaderView(row: row, tool: toolID)
                        }
                        ProjectNotices(row: row, tool: toolID)
                        Group {
                            if case .failed(let reason) = model.projectState(projectID) {
                                // Show why the calculation failed so the spinner doesn't run indefinitely.
                                Text(verbatim: reason)
                                    .foregroundStyle(.supportingText)
                            } else {
                                LoadingView()
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .containerRelativeFrame(.vertical) { height, _ in
                        max(0, height - 2 * Layout.pagePadding)
                    }
                }
            } else {
                Text("This project isn't in the setups on screen")
                    .foregroundStyle(.supportingText)
                    .containerRelativeFrame(.vertical) { height, _ in
                        max(0, height - 2 * Layout.pagePadding)
                    }
            }
        }
        // Recalculate from the current state on entry, a tool or setup change, or receipt of a new report.
        .task(id: reloadKey) {
            await model.loadProject(projectID)
        }
    }

    /// Triggers recalculation of project page data whenever the project, current tool, displayed setups, or report
    /// changes.
    private var reloadKey: String {
        let tool = String(describing: model.projectTool(projectID))
        return "\(projectID)|\(tool)|\(model.shown.map(\.setup))|\(model.reportVersion)"
    }
}

/// The project overview header shows the folder icon and name. Below them are the path, trust status, and last time
/// this tool was used here. The setup selector sits on the right.
private struct ProjectHeaderView: View {
    /// The project's name, path and records from each tool.
    let row: ProjectRow
    /// The tool currently in view.
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Shows the project's location, the trust status this tool recorded, and when it was last used here.
    var body: some View {
        let facts = row.facts(of: tool)
        HStack(alignment: .center, spacing: Layout.headerGap) {
            Image(systemName: "folder.fill")
                .font(.title)
                .foregroundStyle(.white)
                .frame(width: Layout.pageIconSize, height: Layout.pageIconSize)
                .background(
                    Color.accentColor,
                    in: RoundedRectangle(cornerRadius: Layout.pageIconSize * Layout.badgeCornerRatio)
                )
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: Layout.titleGap) {
                Text(verbatim: row.name)
                    .font(.largeTitle.weight(.semibold))
                    .accessibilityIdentifier("project-title:\(row.name)")
                HStack(spacing: Layout.tightSpacing) {
                    // Truncate long paths in the middle to keep trust status and last use visible. Show the full path
                    // on hover.
                    Text(verbatim: row.path)
                        .truncationMode(.middle)
                        .layoutPriority(-1)
                        .help(Text(verbatim: row.path))
                    if let facts {
                        if let trust = facts.trust {
                            separator
                            Label {
                                Text(verbatim: trust ? String(localized: "Trusted") : String(localized: "Not trusted"))
                            } icon: {
                                // Color only the icon so the small text stays legible against the page background.
                                Image(systemName: trust ? "checkmark.shield" : "xmark.shield")
                                    .foregroundStyle(trust ? Color.green : Color.orange)
                            }
                        }
                        if let lastUsed = facts.lastUsed {
                            separator
                            Text(
                                "Last used \(tool.name): \(Date(timeIntervalSince1970: TimeInterval(lastUsed)), format: .relative(presentation: .named))"
                            )
                        }
                    }
                }
                .lineLimit(1)
                .font(.callout)
                .foregroundStyle(.supportingText)
            }
            Spacer()
            if let selected = model.tool(tool), let setup = model.shownSetup(of: selected) {
                SetupMenu(tool: selected, setup: setup)
            }
        }
    }

    /// A dot between two items. VoiceOver only needs to read the text on either side in order.
    private var separator: some View {
        Text(verbatim: "·").accessibilityHidden(true)
    }
}

/// Notices at the top of each project page for temporary viewing or a project that isn't trusted yet. Takes no space
/// when neither applies.
private struct ProjectNotices: View {
    let row: ProjectRow
    /// The tool currently in view.
    let tool: ToolId
    /// Some configuration takes effect only once the user trusts this project.
    var waitsForTrust = false
    @Environment(ConfigurationModel.self) private var model

    @ViewBuilder var body: some View {
        if row.preview, let session = model.currentSidebar?.preview, session.project == row.id {
            HStack(spacing: Layout.headerGap) {
                Label("Temporary preview", systemImage: "clock")
                    .foregroundStyle(.supportingText)
                    .accessibilityIdentifier("project:preview")
                Button("End preview") { Task { await model.closePreview(session) } }
                    .textAction()
                    .disabled(!model.canUseCurrentScope)
                    .accessibilityIdentifier("project:endPreview")
            }
        }
        if let trustNote { NoteView(text: trustNote) }
    }

    /// Explains which configuration has no effect because the project isn't trusted. Claude Code and Codex each record
    /// this in their own files and skip different content. For other tools, the notice says some configuration awaits
    /// trust and individual rows identify it.
    private var trustNote: String? {
        switch tool {
        case .claudeCode where trust == false:
            String(
                localized:
                    "You haven't trusted this project: its own allow rules, added folders and approvals of .mcp.json servers count only after you accept the trust dialog."
            )
        case .codex where trust == false:
            String(
                localized:
                    "Codex skips project instructions because this project is marked as untrusted. It still discovers skills in .agents/skills."
            )
        default:
            waitsForTrust
                ? String(localized: "Some of this project’s configuration takes effect only after you trust it in \(tool.name).") : nil
        }
    }

    private var trust: Bool? { row.facts(of: tool)?.trust }
}

private extension ProjectRow {
    /// The facts this tool recorded about the project.
    func facts(of tool: ToolId) -> ProjectTool? {
        tools.first { $0.tool == tool }
    }
}

/// A one-sentence notice on an orange background.
private struct NoteView: View {
    let text: String

    var body: some View {
        Label {
            Text(verbatim: text)
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
        }
        .padding(Layout.cardPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.orange.opacity(Layout.tagTint), in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
    }
}

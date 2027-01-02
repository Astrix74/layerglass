// The configuration toolbar puts the scope on the left and the tool and client on the right, forming a single path on
// one glass background.
import SwiftUI

extension ConfigurationModel {
    /// Lists only tools with local evidence. Within a project, includes only tools registered in the project row.
    var selectableTools: [ToolId] {
        if let projectID { return projectRow(projectID)?.tools.map(\.tool) ?? [] }
        guard let report else { return startingTools.filter { $0.status != .notFound }.map(\.id) }
        return report.tools.filter { $0.status != .notFound && $0.status != .projectOnly }.map(\.id)
    }

    /// Switches to a project or the whole Mac (`nil`). Keeps the current tool selected if the project also uses it.
    func openScope(_ row: ProjectRow?) {
        let used = row.map { row in row.tools.first { $0.tool == currentTool }?.tool ?? projectTool(row.id) } ?? currentTool
        if let used {
            enter(row?.id, tool: used)
        } else {
            visit(row.map { .project($0.id) } ?? .overview, tab: row == nil ? nil : .summary)
        }
    }

    /// The scope to pass to the next module. Until the project loads, uses the tool selected when the project opened.
    /// Returns `nil` if the tool isn't known yet.
    var scopeSelection: WindowScope.Selection? {
        (currentTool ?? windowNavigation.tool ?? preferredTool).map {
            .init(
                tool: $0, project: projectID, projectName: projectID.map { title(of: .project($0)) }, shown: shown,
                clients: selectedClients)
        }
    }

    /// Saves the current place before switching modules.
    func leave() { left = LeftPlace(navigation: remembered, tool: currentTool, project: projectID) }

    /// Follows the visible module's scope so the sidebar lists kinds for the same tool. All changes while away add just
    /// one history entry. Returning to the original scope restores the original page. Groups the user collapsed stay
    /// collapsed.
    func follow(_ wanted: WindowScope.Selection) {
        guard let left else { return }
        let expanded = configurationExpanded
        if wanted.tool == left.tool, wanted.project == left.project {
            useSetups(wanted)
            // After a folder change, the saved location already excludes the old detail view.
            navigation = self.left?.navigation ?? left.navigation
        } else {
            adopt(wanted)
        }
        configurationExpanded = expanded
        // After a folder change, wait for the project list to load before fetching the project.
        if currentSidebar != nil { loadProjectWhileAway() }
    }

    /// Adopts the scope left by another module. Leaves matching parts alone and records changes in history. The client
    /// stays the same because its selection is local to this module.
    func adopt(_ wanted: WindowScope.Selection) {
        useSetups(wanted)
        if wanted.project != projectID {
            enter(wanted.project, tool: wanted.tool)
        } else if wanted.tool != currentTool {
            changeTool(to: wanted.tool)
        }
    }

    /// Switches each tool to the setup specified in `wanted`.
    private func useSetups(_ wanted: WindowScope.Selection) {
        let changed = Set((shown + wanted.shown).map(\.tool)).filter { tool in
            shown.first { $0.tool == tool } != wanted.shown.first { $0.tool == tool }
        }
        guard !changed.isEmpty else { return }
        for tool in changed { selectSetup(wanted.shown.first { $0.tool == tool }?.setup, of: tool) }
        // The detail view that was open when the user left belongs to the previous folder.
        left?.navigation.clearDetails()
        Task { await loadSidebar(forgetting: true) }
    }
}

/// Shows the scope and tool from left to right and truncates long project names in the middle.
struct ConfigurationToolbar: View {
    /// Hides the controls when the module stops.
    let module: ConfigurationModule

    /// Compresses the scope name first when space is tight so the tool name stays readable.
    var body: some View {
        if let model = module.model {
            HStack(spacing: 0) {
                ConfigurationScope(inspectProject: module.requestInspection)
                    .disabled(!model.canUseCurrentScope)
                HStack(spacing: 0) {
                    ToolPicker(tools: model.selectableTools, selected: model.currentTool, choose: model.changeTool)
                    ClientPicker()
                }
                .layoutPriority(1)
            }
            .scopeControls()
            .environment(model)
        }
    }
}

/// Combines scope selection with project inspection. Opens the picker, shows the project under inspection, and offers a
/// button to end inspection.
private struct ConfigurationScope: View {
    /// Asks the configuration module to open the system picker through its workspace window.
    let inspectProject: () -> Void
    @Environment(ConfigurationModel.self) private var model
    /// Hands off to the main window only when the user chooses to inspect a project. Dismissing or canceling the
    /// popover never opens a folder on its own.
    @State private var inspectOnDismiss = false
    @State private var choosing = false

    /// Shows an alert explaining why the read failed.
    var body: some View {
        ScopePicker(
            choosing: $choosing,
            project: model.projectID.map { model.title(of: .project($0)) },
            current: model.projectID,
            projects: model.projects.filter { !$0.preview },
            busy: model.inspectingProject
        ) { row in
            model.openScope(row)
        } closed: {
            // Let the popover release keyboard focus before attaching the system picker to the main window.
            guard inspectOnDismiss else { return }
            inspectOnDismiss = false
            inspectProject()
        } extra: { dismiss in
            inspection(dismiss)
        }
        .alert(
            "Couldn’t inspect the project",
            isPresented: Binding(
                get: { model.inspectionProblem != nil }, set: { if !$0 { model.inspectionProblem = nil } }
            )
        ) {
            Button("OK") { model.inspectionProblem = nil }
        } message: {
            Text(verbatim: model.inspectionProblem ?? "")
        }
    }

    /// Pins project inspection above the project list. Selection, paths, and tool preferences work the same way as for
    /// regular projects.
    @ViewBuilder private func inspection(_ dismiss: @escaping () -> Void) -> some View {
        ScopeRow(title: String(localized: "Inspect project…"), symbol: "folder.badge.questionmark") {
            inspectOnDismiss = true
            dismiss()
        }
        .disabled(!model.canUseCurrentScope)
        .accessibilityIdentifier("scope:preview")
        if let session = model.currentSidebar?.preview, let row = model.projectRow(session.project) {
            Divider().padding(.horizontal, Layout.cardRowPadding).padding(.vertical, Layout.tightSpacing)
            HStack {
                Text("Temporary preview").font(.caption).foregroundStyle(.supportingText)
                Spacer()
                Button("End preview") {
                    dismiss()
                    Task { await model.closePreview(session) }
                }
                .textAction()
                .disabled(!model.canUseCurrentScope)
                .accessibilityIdentifier("scope:endPreview")
            }
            .padding(.horizontal, Layout.cardRowPadding)
            ScopeRow(project: row, selected: row.id == model.projectID) {
                dismiss()
                model.openScope(row)
            }
            .accessibilityIdentifier("project:\(row.name)")
        }
    }
}

/// Shows a picker next to the tool name when several clients are installed for that tool.
private struct ClientPicker: View {
    @Environment(ConfigurationModel.self) private var model

    /// Hides the picker when there's only one client.
    var body: some View {
        if !model.selectableTools.isEmpty, let tool = model.currentTool, let client = model.client(for: tool),
            model.clients(for: tool).count > 1
        {
            Picker(selection: Binding(get: { client.id }, set: { model.chooseClient($0, for: tool) })) {
                ForEach(model.clients(for: tool), id: \.id) { entry in
                    Text(verbatim: [entry.summary, entry.location].joined(separator: " · "))
                        .tag(entry.id)
                }
            } label: {
                Text("Client")
            } currentValueLabel: {
                Text(verbatim: client.channel)
            }
            .scopeMenu(showing: client.channel)
            .disabled(model.switchingClient)
            .help(client.location)
            .accessibilityIdentifier("toolbar:clients")
        }
    }
}

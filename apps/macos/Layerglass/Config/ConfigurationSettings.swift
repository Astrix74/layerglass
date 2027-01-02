// The Configuration section in Settings lists folders the user added manually. The app gets the section through
// WindowModule without knowing its contents.

import SwiftUI

/// A heading row that expands to list added folders. Doesn't read registrations while collapsed.
struct ConfigurationSettings: View {
    /// The Configuration module in the most recently used window.
    let module: ConfigurationModule
    /// Opens Configuration in the most recently used window.
    let show: () -> Void
    /// Closes the Settings window.
    let close: () -> Void
    @State private var expanded = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Settings follows the most recently used window and reloads the list when that window changes.
    var body: some View {
        Section {
            Button {
                withAnimation(reduceMotion ? nil : Motion.move) { expanded.toggle() }
            } label: {
                HStack {
                    Text("Folders you added")
                    Spacer()
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .foregroundStyle(.secondary)
                }.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("settings:folders")
        }
        if expanded {
            AddedFolders(module: module, show: show, close: close)
                .id(ObjectIdentifier(module))
        }
    }
}

/// Lists the folders users have added and lets them add or remove folders. Returns to the main window after adding a
/// folder successfully. Removal affects only the registration and leaves the folder's contents intact.
private struct AddedFolders: View {
    /// The Configuration module in the most recently used window.
    let module: ConfigurationModule
    /// Opens Configuration in the most recently used window because adding a folder requires the module to be running.
    let show: () -> Void
    /// Closes the Settings window after a successful addition.
    let close: () -> Void
    @State private var problem: String?
    /// Removal changes only the registration.
    @State private var notice: String?
    /// While Configuration is inactive, reads only registered paths without drawing conclusions about the directories'
    /// validity.
    @State private var paths: [String]?
    /// Separates errors reading the folder list from errors adding or removing folders. Offers a retry in place if
    /// reading fails.
    @State private var loadFailed = false
    @State private var busy = false

    var body: some View {
        Section {
            if let model = module.model, let report = model.report {
                if report.registeredFolders.isEmpty { Text("None yet").foregroundStyle(.supportingText) }
                ForEach(report.registeredFolders, id: \.id) { folder in
                    AddedFolderRow(folder: folder) { remove(folder, from: model) }.environment(model)
                }
            } else if let paths {
                if paths.isEmpty { Text("None yet").foregroundStyle(.supportingText) }
                ForEach(paths, id: \.self) { path in
                    Text(verbatim: path).lineLimit(1).truncationMode(.middle).help(path)
                }
                if !paths.isEmpty {
                    Button("Open Configuration", action: show)
                }
            } else if loadFailed || module.model?.failure != nil {
                Text("Couldn’t read the saved folders.")
                if module.model == nil { Button("Retry") { Task { await loadPaths() } } }
            } else {
                ProgressView()
            }
            Button("Add Folder…", action: addFolder)
                .accessibilityIdentifier("settings:addFolder")
        } footer: {
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(
                    "Add a separate configuration folder to switch between setups for the same tool."
                )
                Text(verbatim: ToolId.supported.map(\.name).joined(separator: " · ")).font(.caption)
                if let notice { Text(verbatim: notice) }
            }.foregroundStyle(.supportingText)
        }
        .disabled(busy)
        .task(id: module.model == nil) { await loadPaths() }
        .alert(problem ?? "", isPresented: showingProblem) {}
    }

    /// Reads local registrations on demand when expanded. After cancellation, leaves the closed Settings page
    /// untouched.
    private func loadPaths() async {
        paths = nil
        loadFailed = false
        guard module.available, module.model == nil else { return }
        do {
            let saved = try await withFileWatcherPriority { try registeredPaths(volumes: mountedVolumesForApp()) }
            if !Task.isCancelled { paths = saved }
        } catch {
            if !Task.isCancelled { loadFailed = true }
        }
    }

    private var showingProblem: Binding<Bool> {
        Binding(
            get: { problem != nil },
            set: { if !$0 { problem = nil } })
    }

    /// Lets the user choose a folder to add as a setup. Does nothing on cancellation and closes Settings on success.
    private func addFolder() {
        guard module.available, !busy, let path = FolderPanel.choose(), module.available else {
            return
        }
        notice = nil
        show()
        guard let model = module.model else { return }
        busy = true
        Task {
            defer { busy = false }
            await model.refreshing?.value
            guard module.model === model else { return }
            let error = await model.addFolder(at: path)
            guard module.model === model else { return }
            problem = error
            if error == nil {
                close()
            }
        }
    }

    /// Uses only the registration ID supplied by the current report.
    private func remove(_ folder: RegisteredFolder, from model: ConfigurationModel) {
        guard !busy, module.model === model else { return }
        busy = true
        Task {
            defer { busy = false }
            let error = await model.removeFolder(folder.id)
            guard module.model === model else { return }
            problem = error
            notice = error == nil ? String(localized: "No longer shown. Nothing in the folder changed") : nil
        }
    }
}

/// A saved folder registration. Shows tool logos for available setups or a status when the folder is temporarily
/// unreadable. Removal is always available.
private struct AddedFolderRow: View {
    /// Registration details from the core report. The path is for display and actions use the ID.
    let folder: RegisteredFolder
    /// Runs when the user clicks Remove.
    let remove: () -> Void
    /// Looks up the tool associated with this folder in the current report.
    @Environment(ConfigurationModel.self) private var model

    /// Shows which tools use the folder and offers to remove its registration.
    var body: some View {
        HStack(spacing: Layout.rowSpacing) {
            ForEach(tools, id: \.id) { tool in
                ToolBadge(tool: tool.id, size: Layout.sidebarBadgeSize, label: tool.id.name)
            }
            VStack(alignment: .leading, spacing: Layout.titleGap) {
                Text(verbatim: folder.path)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(folder.path)
                if folder.setups.isEmpty {
                    Text("No readable configuration found")
                        .font(.caption)
                        .foregroundStyle(.supportingText)
                }
            }
            Spacer()
            Button("Remove", systemImage: "minus.circle", action: remove)
                .labelStyle(.iconOnly)
                .accessibilityLabel(Text("Remove \(folder.path)"))
                .buttonStyle(.plain)
                .help("Stop showing this setup. The folder itself stays as it is.")
                .accessibilityIdentifier("settings:remove:\(folder.path)")
        }
    }

    /// Lists the tools in the folder in report order. A folder with two configurations shows two logos.
    private var tools: [Tool] {
        (model.report?.tools ?? []).filter { tool in
            tool.setups.contains { folder.setups.contains($0.id) }
        }
    }
}

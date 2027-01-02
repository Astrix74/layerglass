// Passes the directory selected in the system picker to Core for configuration verification and registration, then
// delivers the returned snapshot to the window. Removal changes only the registration. ConfigurationModel.show(_:of:)
// switches between registered setups.

import Foundation

extension ConfigurationModel {
    /// Adds the folder selected in the Open dialog as a setup using its full `path`. On success, opens the tool page
    /// with that setup and returns `nil`. If adding fails, for example because the folder contains no tool
    /// configuration, returns a message for the user. Shows an existing setup directly.
    func addFolder(at path: String) async -> String? {
        guard let core else { return errorSentence(LayerglassError.NoHome) }
        // Queue this operation with file change refreshes so report replacements can't interleave.
        return await inTurn { [self] in
            guard !retired else { return nil }
            do {
                // The core needs a few hundred milliseconds to reread the data, so run it in the background.
                let added = try await withFileWatcherPriority {
                    try core.addFolder(folder: path)
                }
                registrationsChanged?()
                await replaceSnapshot(added.snapshot)
                guard !retired else { return nil }
                if let setup = added.setup,
                    let tool = report?.tools.first(where: { tool in tool.setups.contains { $0.id == setup } })
                {
                    visit(.tool(tool.id))
                    selectSetup(setup, of: tool.id)
                }
                await loadSidebar(forgetting: true)
                return nil
            } catch {
                return errorSentence(error)
            }
        }
    }

    /// Removes the manually added directory registration identified by `registration`. Invalid selections revert to the
    /// default setup. The Settings window shows the outcome.
    func removeFolder(_ registration: String) async -> String? {
        guard let core else { return errorSentence(LayerglassError.NoHome) }
        // Queue this operation with file change refreshes so report replacements can't interleave.
        return await inTurn { [self] in
            guard !retired else { return nil }
            do {
                let snapshot = try await withFileWatcherPriority {
                    try core.removeFolder(registration: registration)
                }
                registrationsChanged?()
                await replaceSnapshot(snapshot)
                guard !retired else { return nil }
                for shown in shown where !(tool(shown.tool)?.setups.contains { $0.id == shown.setup } ?? false) {
                    selectSetup(nil, of: shown.tool)
                }
                panel.close()
                await loadSidebar(forgetting: true)
                return nil
            } catch {
                // Discard stale entries here too if another window removed the registration first.
                if case LayerglassError.NotAddedFolder = error { lookAgain() }
                return errorSentence(error)
            }
        }
    }
}

extension ConfigurationModel {
    /// Accepts directories only from the system picker. Serializes the temporary scan with background refreshes. Each
    /// tool retains its own trust decisions.
    func previewProject(at path: String) async -> String? {
        guard let core else { return errorSentence(LayerglassError.NoHome) }
        let preferred = currentTool
        return await inTurn { [self] in
            guard !retired else { return nil }
            do {
                let preview = try await withFileWatcherPriority {
                    try core.previewProject(selectedFolder: path)
                }
                await replaceSnapshot(preview.snapshot, refreshingVisible: true)
                guard let row = projectRow(preview.project) else {
                    return String(localized: "Choose a local project folder with an available tool.")
                }
                let selected = row.tools.first { $0.tool == preferred }?.tool ?? row.tools.first?.tool
                visit(.project(row.id), tool: selected, tab: .summary)
                return nil
            } catch {
                // Rejecting a new directory preserves a valid previous selection. If the previous authorization was
                // also revoked, accept the core's rebuilt snapshot immediately. Publishing the sidebar clears old
                // history, details, and queries together without waiting for another directory event.
                if let previous = sidebarData?.preview, let snapshot {
                    let shown = self.shown
                    let latest: Snapshot? = await withFileWatcherPriority {
                        if snapshot.projectRows(shown: shown).contains(where: { $0.preview && $0.id == previous.project }) {
                            return nil
                        }
                        return try? core.update(shown: shown).snapshot
                    }
                    if let latest { await replaceSnapshot(latest, refreshingVisible: true) }
                }
                return String(localized: "Choose a local project folder with an available tool.")
            }
        }
    }
}

extension ConfigurationModel {
    /// Closes only the temporary project the button refers to. Runs in sequence with directory replacement and
    /// automatic refreshes so a stale request can't revoke access to a new directory.
    func closePreview(_ session: PreviewSession) async {
        guard let core, !closingPreview, !inspectingProject, sidebarData?.preview == session else { return }
        closingPreview = true
        defer { closingPreview = false }
        await inTurn { [self] in
            guard sidebarData?.preview == session else { return }
            searching = false
            disclosure += 1
            if navigation.current == .project(session.project) { panel.close() }
            guard !retired else { return }
            do {
                let next = try await withFileWatcherPriority { try core.closePreview(project: session) }
                await replaceSnapshot(next, refreshingVisible: true)
            } catch {
                // Replacing the directory outside the app may invalidate access before the user clicks the button.
                // Fetch the current scan again to bring the window up to date.
                guard !retired, let latest = await withFileWatcherPriority({ try? core.scan() }) else { return }
                await replaceSnapshot(latest, refreshingVisible: true)
            }
        }
    }
}

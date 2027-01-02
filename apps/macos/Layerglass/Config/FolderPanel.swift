// The system Open dialog lets the user choose a folder containing a tool's configuration. This is the only path the
// interface passes to the core, which checks it again before accepting it. See "Reading by ID" in
// docs/security-model.md.

import AppKit

/// Returns only one local directory that the user explicitly confirms. Setup registration and temporary inspection have
/// separate prompts and callers.
@MainActor
enum FolderPanel {
    /// Returns the chosen setup folder or nil on cancellation. The caller handles registration.
    static func choose() -> String? {
        let panel = directoryPanel()
        panel.message = String(localized: "Choose a configuration folder")
        panel.prompt = String(localized: "Add")
        return panel.runModal() == .OK ? selectedFolder(panel) : nil
    }

    /// The project picker belongs to the long-lived main window. Starting a second modal event loop in the closing
    /// scope popover isn't safe.
    static func chooseProject(in window: NSWindow) async -> String? {
        guard window.isVisible, window.attachedSheet == nil else { return nil }
        let panel = directoryPanel()
        panel.message = String(localized: "Inspect a project without changing its trust settings")
        panel.prompt = String(localized: "Inspect")
        guard await panel.beginSheetModal(for: window) == .OK else { return nil }
        return selectedFolder(panel)
    }

    /// Creates a new system panel for each request without reusing the previous project's URL or access grant.
    private static func directoryPanel() -> NSOpenPanel {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.showsHiddenFiles = true
        return panel
    }

    /// Preserves the URL's actual spelling and strips the trailing separator the system adds, except at the root.
    private static func selectedFolder(_ panel: NSOpenPanel) -> String? {
        guard let url = panel.url, url.isFileURL else { return nil }
        var path = url.path(percentEncoded: false)
        if path.count > 1, path.hasSuffix("/") { path.removeLast() }
        return path
    }
}

// The app owns open workspace windows and native tabs. The menu bar, Dock and Settings forward commands only to the
// workspace that most recently had focus.
import AppKit
import Observation

/// Registers windows and routes commands. Keeps a closed window for the Dock to restore only if it was the last window,
/// with all access grants revoked.
@MainActor @Observable
final class WorkspaceWindows {
    /// All windows share one queue for writing preferences.
    let settings: WindowPreferences
    /// Tracks only workspaces, excluding system pickers and the Settings window.
    private(set) var current: WorkspaceWindow
    /// Keeps the most recently used window first. When the current window closes, prefers the key window, then the most
    /// recently used remaining window.
    @ObservationIgnored private var windows: [WorkspaceWindow]
    /// The app manages the lifetime of Settings. The toolbar only requests it.
    @ObservationIgnored var openSettings: (() -> Void)?

    /// Creates the first window model before the event loop starts so preferences can load without waiting for window
    /// creation.
    init(settings: WindowPreferences) {
        self.settings = settings
        let first = WorkspaceWindow(settings: settings, modules: InstalledModules.make(settings: settings))
        current = first
        windows = [first]
        first.owner = self
    }

    /// Clicking the Dock icon restores the current window without creating a duplicate workspace.
    func showWorkspace() { current.showWorkspace() }

    /// ⌘N always creates a separate window. The Settings window can't become the parent of a new tab.
    func createWindow() {
        guard NSApp.modalWindow == nil else { return }
        let previous = current.closed ? nil : current.mainWindow
        if current.closed { windows.removeAll() }
        let workspace = add()
        workspace.open(beside: previous)
    }

    /// The system tab bar's plus button and ⌘T share this entry point. A window showing a picker can't accept a new
    /// tab.
    func createTab(in anchor: WorkspaceWindow) {
        guard anchor === current, anchor.isKey, let window = anchor.mainWindow,
            window.attachedSheet == nil, NSApp.modalWindow == nil
        else { return }
        let tab = add()
        tab.open(beside: window, asTab: true)
    }

    /// Passes only ordinary preferences to a new session. Leaves tool scope, content, search and folder access grants
    /// behind.
    private func add() -> WorkspaceWindow {
        let next = WorkspaceWindow(settings: settings, modules: InstalledModules.make(settings: settings))
        next.owner = self
        windows.insert(next, at: 0)
        current = next
        return next
    }

    /// Accepts focus notifications only from registered windows. Rechecks existing sources when a background tab comes
    /// to the foreground.
    func focused(_ workspace: WorkspaceWindow) {
        guard workspace !== current, windows.contains(where: { $0 === workspace }) else { return }
        windows.removeAll { $0 === workspace }
        windows.insert(workspace, at: 0)
        current = workspace
        workspace.state.lookAgain()
    }

    /// AppKit may already have moved focus to another tab by the time a window closes. Selects a successor only if the
    /// current window closes.
    func closed(_ workspace: WorkspaceWindow) {
        guard windows.count > 1 else { return }
        windows.removeAll { $0 === workspace }
        workspace.owner = nil
        if current === workspace, let next = windows.first(where: { $0.isKey }) ?? windows.first {
            focused(next)
        }
    }

    /// Windows in a group share their minimized state. Returns the window itself if AppKit hasn't created a tab group
    /// yet.
    private func group(of workspace: WorkspaceWindow) -> [WorkspaceWindow] {
        guard let members = workspace.mainWindow?.tabbedWindows, !members.isEmpty else { return [workspace] }
        return windows.filter { candidate in members.contains { $0 === candidate.mainWindow } }
    }

    /// Minimizing a group doesn't notify every background tab.
    func suspendGroup(of workspace: WorkspaceWindow) {
        for member in group(of: workspace) { member.suspend() }
    }

    /// Restores the group while keeping snapshots and search hosts separate.
    func resumeGroup(of workspace: WorkspaceWindow) {
        for member in group(of: workspace) { member.resume() }
    }

    /// Hiding the app revokes all access grants, including those in background tabs.
    func hide() {
        for workspace in windows { workspace.suspend() }
    }

    /// Opening Settings leaves closed and minimized windows alone.
    func unhide() {
        for workspace in windows {
            guard let window = workspace.mainWindow, window.isVisible, !window.isMiniaturized else { continue }
            resumeGroup(of: workspace)
        }
    }
}

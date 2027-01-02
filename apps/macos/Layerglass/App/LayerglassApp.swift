// AppKit entry point. The main menu, status bar and Dock send commands to the current workspace. The app creates
// Settings only once.
import Combine
import SwiftUI

/// Holds global preferences and the window list. Each window's delegate handles its own access grants, navigation and
/// searches.
@main
@MainActor
final class LayerglassApp: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    /// The test host doesn't access the user's system preferences or native configuration.
    private let preferences = WindowPreferences(defaults: UnitTestHost.active ? nil : .standard)
    private(set) lazy var windows = WorkspaceWindows(settings: preferences)
    /// The menu observes the current window while visible and looks up the latest target when a command runs.
    private lazy var status = StatusMenu(app: self, windows: windows)
    private var settingsWindow: SettingsWindow?
    private var hasDrawn = false
    /// The modules available in the most recently used window. The system menu uses them to decide which commands to
    /// offer.
    var availableModules: [any WindowModule] { windows.current.state.modules.filter(\.available) }

    /// Dock commands target the same window as the system menu bar.
    @objc private func restoreWorkspace() { showWorkspace() }

    /// Omits scopes, filenames, queries and project paths from the app's Dock commands.
    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: String(localized: "Show Layerglass"), action: #selector(restoreWorkspace), keyEquivalent: "").target = self
        menu.addItem(withTitle: String(localized: "New Window"), action: #selector(newWorkspace), keyEquivalent: "").target = self
        if !availableModules.isEmpty {
            menu.addItem(withTitle: String(localized: "Search"), action: #selector(searchWorkspace), keyEquivalent: "").target = self
        }
        for module in availableModules { addCommands(of: module, to: menu, keys: false) }
        menu.addItem(.separator())
        menu.addItem(withTitle: String(localized: "Settings…"), action: #selector(openSettings), keyEquivalent: "").target = self
        return menu
    }

    /// Ties menu shortcuts to the current workspace. The separate Settings window doesn't receive navigation shortcuts.
    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        let current = windows.current
        if menuItem.action == #selector(newWorkspace) { return NSApp.modalWindow == nil }
        if menuItem.action == #selector(newTab) {
            return current.isKey && current.mainWindow?.attachedSheet == nil && NSApp.modalWindow == nil
        }
        let module = current.state.current
        if menuItem.action == #selector(searchWorkspace) { return current.canPerformCommand(in: module) && module.canSearch }
        if menuItem.action == #selector(runModuleCommand(_:)) {
            guard let target = moduleCommand(for: menuItem)?.module else { return false }
            return current.canPerformCommand(in: target) && (menuItem.keyEquivalent.isEmpty || current.isKey)
        }
        if menuItem.action == #selector(openModule(_:)) {
            let target = self.module(for: menuItem)
            menuItem.state = target === module ? .on : .off
            return current.isKey && target?.available == true && !module.searching
        }
        guard menuItem.action == #selector(navigate(_:)) else { return true }
        guard current.isKey, module.running, !module.searching else { return false }
        switch menuItem.keyEquivalent {
        case "s": return current.state.hasSidebar
        case "k": return current.canPerformCommand(in: module) && module.canSearch
        case "[": return module.canGoBack
        case "]": return module.canGoForward
        default: return false
        }
    }

    /// Unit tests use the app process and the same event loop without accessing personal directories or creating
    /// production windows.
    static func main() {
        let controller = LayerglassApp()
        controller.preferences.load()
        let app = NSApplication.shared
        app.delegate = controller
        app.setActivationPolicy(.regular)
        withExtendedLifetime(controller) { app.run() }
    }

    /// Distinguishes new windows from new tabs. The system still handles switching, detaching and merging tabs.
    func applicationDidFinishLaunching(_ notification: Notification) {
        guard !UnitTestHost.active else { return }
        NSWindow.allowsAutomaticWindowTabbing = false
        windows.openSettings = { [weak self] in self?.openSettings() }
        installMenu()
        preferences.commandsChanged = { [weak self] in
            guard let self else { return }
            NSApp.appearance = preferences.appearance.system
            if !preferences.isEnabled("improve") {
                InstalledModules.reviews.stop()
            } else if hasDrawn {
                InstalledModules.reviews.resumeSchedules()
            }
            updateCommands()
        }
        NSApp.appearance = preferences.appearance.system
        updateCommands()
        DispatchQueue.main.async {
            self.windows.current.open()
            Self.afterDrawing {
                self.hasDrawn = true
                self.status.install()
                if self.preferences.isEnabled("improve") { InstalledModules.reviews.resumeSchedules() }
            }
        }
    }

    /// Runs once when the main thread is about to sleep after drawing the content already laid out. The first
    /// installation of the menu bar icon after a reboot takes about 0.16 seconds on the main thread. Installing it
    /// before drawing the window would delay the first screen. Core Animation also commits the frame at this point, so
    /// scheduling this action last ensures it runs after the commit.
    private static func afterDrawing(_ action: @escaping @MainActor () -> Void) {
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, false, .max) { _, _ in
            MainActor.assumeIsolated(action)
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
    }

    /// Rechecks when the window returns to the foreground, the Mac wakes from sleep or the date changes at midnight.
    /// The workspace notification center posts wake events. Midnight notifications may arrive on another thread.
    static func refreshEvents(
        application: NotificationCenter = .default,
        workspace: NotificationCenter = NSWorkspace.shared.notificationCenter
    ) -> some Publisher<Notification, Never> {
        application.publisher(for: NSApplication.didBecomeActiveNotification)
            .merge(
                with: workspace.publisher(for: NSWorkspace.didWakeNotification),
                application.publisher(for: .NSCalendarDayChanged).receive(on: DispatchQueue.main))
    }

    /// Handles hiding and restoring the app for each open workspace.
    func applicationDidHide(_ notification: Notification) { windows.hide() }
    func applicationDidUnhide(_ notification: Notification) { windows.unhide() }

    /// Reopens the same window from the Dock. Allows the main window to return even when Settings is visible.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showWorkspace()
        return false
    }

    /// The Settings window has no configuration model, so all entry points explicitly target the most recently used
    /// workspace window.
    func showWorkspace() { windows.showWorkspace() }
    @objc func newWorkspace() { windows.createWindow() }
    @objc func newTab() { windows.createTab(in: windows.current) }
    @objc func searchWorkspace() { windows.current.searchWorkspace() }

    /// Keeps tasks running if the user cancels quitting. Once the user confirms, waits for tools to stop and pending
    /// changes to finish writing.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let reviews = InstalledModules.reviews
        let saving = preferences.saving != nil || (preferences.failed && preferences.value != nil)
        guard saving || reviews.needsStop else { return .terminateNow }
        Task {
            if !(await preferences.flush()) {
                let alert = NSAlert()
                alert.messageText = String(localized: "Changes are active but haven’t been saved.")
                alert.addButton(withTitle: String(localized: "Cancel"))
                alert.addButton(withTitle: String(localized: "Quit Without Saving"))
                guard alert.runModal() == .alertSecondButtonReturn else {
                    sender.reply(toApplicationShouldTerminate: false)
                    return
                }
            }
            await reviews.stop()?.value
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    /// Creates the Settings window only once. Returns to the main window after successfully adding a folder.
    @objc func openSettings() {
        guard NSApp.modalWindow == nil else { return }
        if NSApp.isHidden { NSApp.unhide(nil) }
        NSApp.activate()
        if let settingsWindow {
            settingsWindow.makeKeyAndOrderFront(nil)
            return
        }
        @Bindable var menu = status
        let appearance = Binding(
            get: { [preferences] in preferences.appearance },
            set: { [preferences] in
                preferences.setAppearance($0)
                NSApp.appearance = $0.system
            })
        let form = AppSettingsView(
            showInMenuBar: $menu.shown, appearance: appearance, preferences: preferences,
            resize: { [weak self] in self?.settingsWindow?.fit($0) }
        ) { [weak self, windows] in
            ModuleSettings(windows: windows) { [weak self] in self?.settingsWindow?.close() }
        }
        let host = NSHostingController(rootView: form)
        // The window animates its own height changes.
        host.sizingOptions = []
        let window = SettingsWindow(contentViewController: host)
        // Save the window first so it can receive the height that layout reports when we set the size below.
        settingsWindow = window
        window.styleMask = [.titled, .closable]
        window.tabbingMode = .disallowed
        // Expanding a settings section adds controls that Tab must reach too.
        window.autorecalculatesKeyViewLoop = true
        window.title = String(localized: "Settings")
        window.isReleasedWhenClosed = false
        window.setContentSize(NSSize(width: Layout.settingsWidth, height: Layout.settingsHeight))
        window.center()
        window.makeKeyAndOrderFront(nil)
    }

    /// Routes menu shortcuts through the same navigation path. Leaves the underlying page unchanged while Settings or
    /// search is open.
    @objc func navigate(_ sender: NSMenuItem) {
        guard validateMenuItem(sender) else { return }
        let state = windows.current.state
        switch sender.keyEquivalent {
        case "[": state.current.move(by: -1)
        case "]": state.current.move(by: 1)
        case "k": searchWorkspace()
        case "s": state.sidebarVisible.toggle()
        default: break
        }
    }
}

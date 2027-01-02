// Each native window or tab owns its modules, search host and folder picker. Modules are installed here and
// WorkspaceWindows forwards system menu commands.
import SwiftUI

/// Recalculates the key view order on every Tab press. The system updates it as controls come and go, but on macOS 26
/// it can still lag behind after scrolling a long, lazily populated list. Focus may stick on a row in the middle or
/// skip later rows.
private final class TabOrderedWindow: NSWindow {
    /// Only marks the order as stale here. The system recalculates it when looking for the previous or next control.
    /// https://developer.apple.com/documentation/appkit/nswindow/recalculatekeyviewloop()
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.specialKey == .tab || event.specialKey == .backTab { recalculateKeyViewLoop() }
        super.sendEvent(event)
    }
}

/// The window delegate doesn't retain other windows or use the global key window to find the target for an access
/// request.
@MainActor
final class WorkspaceWindow: NSObject, NSWindowDelegate {
    private let settings: WindowPreferences
    /// This window's modules and sidebar state. Only ordinary navigation can be restored after the window closes.
    let state: WindowState
    /// Each native tab is a separate window too. The workspace list owns its controller.
    private(set) var mainWindow: NSWindow?
    /// System window notifications update the current command target.
    weak var owner: WorkspaceWindows?
    /// Hiding the app also changes the window's system visibility, so this flag separately tracks whether the user
    /// closed it.
    private(set) var closed = false
    /// Only the workspace currently accepting input receives keyboard commands.
    var isKey: Bool { !closed && mainWindow?.isKeyWindow == true }
    /// The main window owns the search panel. Closing search hides the editor and SearchPalette clears the query, focus
    /// and results.
    private weak var searchHost: NSView?
    /// The control that had keyboard focus before search opened and gets it back when search closes.
    private weak var focusBeforeSearch: NSView?
    /// A command that needs the restored window to have keyboard focus. The command receives this window when it runs.
    /// Only one command can wait during restoration. Closing, hiding or minimizing the window again cancels it.
    private var pendingCommand: ((NSWindow) -> Void)?
    /// The contents of the system toolbar. The window retains the toolbar itself but doesn't retain its delegate.
    private lazy var toolbar = WindowToolbar(state: state) { [weak self] in self?.owner?.openSettings?() }

    /// Loads modules and registers settings before app launch or a user command creates the system window. The
    /// `modules` array belongs exclusively to this window and must have at least one entry.
    init(settings: WindowPreferences, modules: [any WindowModule]) {
        self.settings = settings
        state = WindowState(modules: modules)
        super.init()
        for module in modules {
            module.runCommand = { [weak self, weak module] command in
                if let module { self?.run(command, of: module) }
            }
        }
        state.didLeaveModule = { [weak self] in
            self?.pendingCommand = nil
            self?.searchHost?.removeFromSuperview()
            if let panel = self?.mainWindow?.attachedSheet as? NSOpenPanel { panel.cancel(nil) }
        }
        settings.register(state)
    }

    /// Reuses the main window's last position and staggers new windows. AppKit sizes native tabs.
    func open(beside previous: NSWindow? = nil, asTab: Bool = false) {
        guard mainWindow == nil else { return }
        let window = TabOrderedWindow(
            contentRect: NSRect(origin: .zero, size: WindowLayout.initial),
            styleMask: [.titled, .closable, .resizable, .miniaturizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        mainWindow = window
        window.isReleasedWhenClosed = false
        window.tabbingIdentifier = "layerglass.workspace"
        // Switching pages replaces the controls. By default, the window sets the tab order only when it first appears,
        // leaving later controls unreachable with Tab.
        window.autorecalculatesKeyViewLoop = true
        window.contentMinSize = NSSize(width: Layout.windowMinWidth, height: Layout.windowMinHeight)
        let content = WorkspaceContent(
            window: state, settings: settings,
            presentSearch: { [weak self] in self?.presentSearch($0) },
            openSettings: { [weak self] in self?.owner?.openSettings?() }
        )
        .onReceive(LayerglassApp.refreshEvents()) { [state] _ in state.lookAgain() }

        let host = WorkspaceHost(rootView: content)
        host.sizingOptions = []
        let sidebar = NSHostingView(rootView: ModuleSidebar().environment(state))
        sidebar.sizingOptions = []
        let split = WindowSplit(state: state, sidebar: sidebar, page: host)
        // Wrap the split view in another container so the search panel can sit alongside it in the hierarchy and cover
        // both columns.
        let root = NSViewController()
        root.view = NSView(frame: NSRect(origin: .zero, size: WindowLayout.initial))
        root.addChild(split)
        split.view.frame = root.view.bounds
        split.view.autoresizingMask = [.width, .height]
        root.view.addSubview(split.view)
        window.contentViewController = root
        toolbar.install(in: window, split: split)
        window.delegate = self
        // The toolbar changes the window frame. Install it before laying out the new window relative to the previous
        // window's frame so tabs stay in the same position.
        if let previous {
            window.setFrame(previous.frame, display: false)
            if asTab {
                previous.addTabbedWindow(window, ordered: .above)
            } else {
                // The first call positions the window at the original window's top left. The return value gives the
                // next window's position.
                // https://developer.apple.com/documentation/appkit/nswindow/cascadetopleft(from:)
                let corner = NSPoint(x: previous.frame.minX, y: previous.frame.maxY)
                let next = window.cascadeTopLeft(from: corner)
                window.cascadeTopLeft(from: next)
            }
        } else {
            window.center()
            window.setFrameAutosaveName("main")
            window.setFrameUsingName("main", force: true)
        }
        showWorkspace()
    }

    /// Search and the page are direct children of the content view. Reuses the overlay and scroll container and creates
    /// a single-line editor for each input session.
    private func presentSearch(_ visible: Bool) {
        guard let window = mainWindow, let area = window.contentView else { return }
        if visible, searchHost?.isHidden != false { focusBeforeSearch = window.firstResponder as? NSView }
        if searchHost == nil, visible, state.current.searching {
            let host = NSHostingView(rootView: state.current.searchPanel)
            host.sizingOptions = []
            host.frame = area.bounds
            area.addSubview(host)
            searchHost = host
        }
        guard let host = searchHost else { return }
        if visible {
            host.frame = area.bounds
            host.autoresizingMask = [.width, .height]
            host.isHidden = false
        } else {
            // AppKit may still use the hidden host's frame to find VoiceOver targets. Move it outside the window's hit
            // area without changing its size. Don't shrink the scroll container to zero or resize it while closed. Use
            // the current window size when search next opens.
            host.isHidden = true
            host.autoresizingMask = []
            host.setFrameOrigin(NSPoint(x: -host.frame.width, y: 0))
            // Ending input gives focus to the window. Leave focus alone if the user has already moved it elsewhere or
            // the original control is gone.
            if window.firstResponder === window, let focusBeforeSearch, focusBeforeSearch.window === window {
                window.makeFirstResponder(focusBeforeSearch)
            }
            focusBeforeSearch = nil
        }
    }

    /// The main window and search host are reused, so revoking access can't rely on SwiftUI's onDisappear alone.
    private func endInteraction() {
        pendingCommand = nil
        focusBeforeSearch = nil
        state.suspend()
        mainWindow?.makeFirstResponder(nil)
        presentSearch(false)
    }

    /// The plus button in the native tab bar uses the menu command and always targets the window that issued the
    /// action.
    @objc func newWindowForTab(_ sender: Any?) { owner?.createTab(in: self) }

    /// Closing a tab releases only its own resources. Other tabs keep their searches, history and access grants.
    func windowWillClose(_ notification: Notification) {
        closed = true
        endInteraction()
        owner?.closed(self)
    }

    /// Revokes temporary access for every tab when the window and its whole tab group are minimized.
    func windowWillMiniaturize(_ notification: Notification) { owner?.suspendGroup(of: self) }

    /// Prevents asynchronous requests from taking keyboard focus in the background after the app is hidden or the
    /// window group is minimized.
    func suspend() { endInteraction() }

    /// Each tab rereads from disk on restore. A closed workspace reopens only on an explicit request to show it.
    func resume() {
        guard !closed else { return }
        state.resume()
    }

    /// Restores the existing window and preserves ordinary navigation. Respects the modal session while a system picker
    /// is open.
    func showWorkspace() {
        guard let window = mainWindow, NSApp.modalWindow == nil else { return }
        if NSApp.isHidden { NSApp.unhide(nil) }
        closed = false
        state.resume()
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    /// Whether `module` can run a search or one of its own commands now. Neither is allowed while a picker is open, the
    /// module is switching sources or a command is already pending.
    func canPerformCommand(in module: any WindowModule) -> Bool {
        module.available && module.acceptsCommands && pendingCommand == nil
            && mainWindow != nil
            && mainWindow?.attachedSheet == nil && NSApp.modalWindow == nil
    }

    /// Restores the main window before giving focus to search.
    func searchWorkspace() { request { [state] _ in state.current.searching = true } }

    /// Runs a command owned by `module`. The system menu, menu bar icon, Dock and module controls all use this entry
    /// point.
    func run(_ command: ModuleCommand, of module: any WindowModule) {
        state.open(module)
        request(command.perform)
    }

    /// Restores the window and opens `module`. Settings sections use this to return to the main window.
    func show(_ module: any WindowModule) {
        state.open(module)
        showWorkspace()
    }

    /// System window animations determine whether activation or restoration of the minimized window finishes first.
    private func request(_ command: @escaping (NSWindow) -> Void) {
        guard canPerformCommand(in: state.current) else { return }
        showWorkspace()
        let module = state.current
        guard module.running else { return }
        pendingCommand = command
        performPendingCommand()
        // When restoring a hidden window, system activation and the current scan can finish in either order. Stopping
        // the module cancels the pending command.
        Task { [weak self] in
            await module.settle()
            guard let self, state.current === module else { return }
            performPendingCommand()
        }
    }

    /// Switching tabs changes only the command target. Each tab keeps its own search session and temporary project.
    func windowDidBecomeKey(_ notification: Notification) {
        guard !closed else { return }
        owner?.focused(self)
        performPendingCommand()
    }

    /// Cancels pending searches and picker requests before handing off focus and masks any sensitive values that were
    /// visible.
    func windowDidResignKey(_ notification: Notification) {
        pendingCommand = nil
        for module in state.modules where module.running { module.hideSecrets() }
    }

    /// Rechecks keyboard focus after the restore animation finishes.
    func windowDidDeminiaturize(_ notification: Notification) {
        if !NSApp.isHidden { owner?.resumeGroup(of: self) }
        performPendingCommand()
    }

    /// Events can arrive synchronously. Removes the request before running it so the same action runs only once.
    private func performPendingCommand() {
        guard let command = pendingCommand, let window = mainWindow,
            window.isKeyWindow, !window.isMiniaturized
        else { return }
        guard state.current.running, !state.current.loading else { return }
        pendingCommand = nil
        guard canPerformCommand(in: state.current) else { return }
        command(window)
    }
}

/// App notices and the current module's content. Settings remains accessible from the workspace window even with all
/// modules off.
private struct WorkspaceContent: View {
    /// This window's modules and sidebar state.
    let window: WindowState
    /// The app preferences shared by all windows.
    let settings: WindowPreferences
    /// Opens or closes the search panel.
    let presentSearch: (Bool) -> Void
    /// Opens the separate app Settings window.
    let openSettings: () -> Void

    /// Shows a warning at the top if preference changes couldn't be saved, leaving the current content visible.
    var body: some View {
        if window.modules.contains(where: \.enabled) {
            WindowView(presentSearch: presentSearch) { PreferencesStatus(settings: settings) }
                .environment(window)
                .safeAreaInset(edge: .top) {
                    if settings.failed, settings.value != nil { PreferenceWarning(settings: settings) }
                }
                .onChange(of: settings.appearance, initial: true) { NSApp.appearance = settings.appearance.system }
        } else {
            ContentUnavailableView {
                Label("All modules are off", systemImage: "square.3.layers.3d")
            } actions: {
                Button("Settings…", action: openSettings)
                    .accessibilityIdentifier("workspace:settings")
            }
        }
    }
}

/// Modules can't start until app preferences load. Shows loading progress and offers a retry if reading fails.
private struct PreferencesStatus: View {
    /// The app preferences shared by all windows.
    let settings: WindowPreferences

    var body: some View {
        if settings.loading {
            ProgressView()
        } else if settings.value == nil {
            ContentUnavailableView {
                Label("Couldn’t read settings.", systemImage: "exclamationmark.triangle")
            } actions: {
                Button("Retry") { settings.retry() }.accessibilityIdentifier("settings:retry")
            }
        }
    }
}

/// Window dimensions on first launch. `Layout` defines the minimum size.
private enum WindowLayout {
    /// The initial workspace size. The frame saved by the system takes precedence on subsequent launches.
    static let initial = NSSize(width: 1280, height: 800)
}

// The app delegate owns the system menu bar item. Settings controls its visibility and ModuleCommands lists the module
// commands.
import SwiftUI

/// Installs the item only while the app is running. Leaves the lifecycles of the Dock, system main menu and existing
/// main window unchanged.
@MainActor
@Observable
final class StatusMenu {
    /// This system interface preference applies only to Layerglass for the current user on this Mac.
    private static let preference = "ShowInMenuBar"
    /// Builds the menu when the status item is first installed. The menu doesn't own the app delegate.
    @ObservationIgnored private let makeMenu: () -> NSMenu
    /// Installs the item once and changes only its visibility afterward. The menu retains no file contents, project
    /// paths or previous scan snapshots.
    @ObservationIgnored private var item: NSStatusItem?
    /// Users can hide or restore the item in Settings. Reading the preference on a cold launch doesn't trigger a write.
    var shown: Bool {
        didSet {
            guard shown != oldValue else { return }
            UserDefaults.standard.set(shown, forKey: Self.preference)
            if shown { install() } else { item?.isVisible = false }
        }
    }

    /// Shows the item by default on first launch. The unit test host never creates this object.
    init(app: LayerglassApp, windows: WorkspaceWindows) {
        // The system menu handles focus, VoiceOver and shortcuts. We build it outside the window, so we can't rely on
        // the system menu bar's locale. Use the language selected for this app explicitly.
        makeMenu = { [weak app] in
            NSHostingMenu(
                rootView: Group {
                    Button(String(localized: "Show Layerglass"), systemImage: "macwindow") { [weak app] in app?.showWorkspace() }
                    Button(String(localized: "New Window"), systemImage: "plus.rectangle") { [weak app] in app?.newWorkspace() }
                    ModuleCommands(windows: windows)
                    Divider()
                    Button(String(localized: "Settings…"), systemImage: "gearshape") { [weak app] in app?.openSettings() }
                    Button(String(localized: "Quit Layerglass"), systemImage: "power") { NSApp.terminate(nil) }
                })
        }
        shown = UserDefaults.standard.object(forKey: Self.preference) as? Bool ?? true
    }

    /// Uses a system template image to adapt to light, dark and high-contrast menu bars.
    func install() {
        guard shown else { return }
        if let item {
            reveal(item)
            return
        }
        let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let name = String(localized: "Layerglass")
        let icon = NSImage(systemSymbolName: "square.3.layers.3d", accessibilityDescription: name)
        icon?.isTemplate = true
        status.button?.image = icon
        status.button?.toolTip = name
        status.button?.setAccessibilityLabel(name)
        status.button?.setAccessibilityIdentifier("layerglass:status")
        status.menu = makeMenu()
        // The system may remember that the item was hidden when the app last quit. Honor the user's explicit choice to
        // show it again.
        item = status
        reveal(status)
    }

    /// Fades the icon in briefly once on installation and each time the user re-enables it. Routine scans add no
    /// ongoing animation.
    private func reveal(_ status: NSStatusItem) {
        status.isVisible = true
        guard let button = status.button else { return }
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            button.alphaValue = 1
            return
        }
        button.alphaValue = Layout.offOpacity
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Layout.statusIconDuration
            button.animator().alphaValue = 1
        }
    }
}

private extension Layout {
    /// The fade-in duration in seconds while the icon is interactive.
    static let statusIconDuration: TimeInterval = 0.18
}

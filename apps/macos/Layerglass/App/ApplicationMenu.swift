// AppKit routes the main menu through the responder chain. Text input, undo, selection, copy and window commands follow
// the current first responder.

import AppKit

extension LayerglassApp {
    /// Hides a module's commands when it's off or its preferences haven't loaded. Also hides navigation when no modules
    /// are available. The delegate still validates keyboard shortcuts when they fire.
    func updateCommands() {
        for menu in NSApp.mainMenu?.items.compactMap({ $0.submenu }) ?? [] {
            for item in menu.items where item.target === self {
                if item.action == #selector(navigate(_:)) { item.isHidden = availableModules.isEmpty }
                if item.action == #selector(runModuleCommand(_:)) {
                    item.isHidden = moduleCommand(for: item)?.module.available != true
                }
                if item.action == #selector(openModule(_:)) { item.isHidden = module(for: item)?.available != true }
            }
        }
    }

    /// Installs the system menu once before the first window appears. The toolbar and menu use the same window actions.
    func installMenu() {
        let bar = NSMenu()
        let app = bar.section(String(localized: "Layerglass"))
        app.command(String(localized: "About Layerglass"), #selector(showAbout)).target = self
        app.command(String(localized: "Check for Updates…"), #selector(checkForUpdates)).target = self
        app.addItem(.separator())
        app.command(String(localized: "Settings…"), #selector(openSettings), ",").target = self
        app.addItem(.separator())
        NSApp.servicesMenu = app.section(String(localized: "Services"))
        app.addItem(.separator())
        app.command(String(localized: "Hide Layerglass"), #selector(NSApplication.hide(_:)), "h")
        app.command(String(localized: "Hide Others"), #selector(NSApplication.hideOtherApplications(_:)), "h", [.option, .command])
        app.command(String(localized: "Show All"), #selector(NSApplication.unhideAllApplications(_:)))
        app.addItem(.separator())
        app.command(String(localized: "Quit Layerglass"), #selector(NSApplication.terminate(_:)), "q")

        let file = bar.section(String(localized: "File"))
        file.command(String(localized: "New Window"), #selector(newWorkspace), "n").target = self
        file.command(String(localized: "New Tab"), #selector(newTab), "t").target = self
        for module in windows.current.state.modules { addCommands(of: module, to: file, keys: true) }
        file.command(String(localized: "Close Window"), #selector(NSWindow.performClose(_:)), "w")

        let edit = bar.section(String(localized: "Edit"))
        edit.command(String(localized: "Undo"), Selector(("undo:")), "z")
        edit.command(String(localized: "Redo"), Selector(("redo:")), "z", [.shift, .command])
        edit.addItem(.separator())
        edit.command(String(localized: "Cut"), #selector(NSText.cut(_:)), "x")
        edit.command(String(localized: "Copy"), #selector(NSText.copy(_:)), "c")
        edit.command(String(localized: "Paste"), #selector(NSText.paste(_:)), "v")
        edit.command(String(localized: "Select All"), #selector(NSText.selectAll(_:)), "a")

        let view = bar.section(String(localized: "View"))
        view.command(String(localized: "Back"), #selector(navigate(_:)), "[").target = self
        view.command(String(localized: "Forward"), #selector(navigate(_:)), "]").target = self
        view.command(String(localized: "Search"), #selector(navigate(_:)), "k").target = self
        view.command(String(localized: "Toggle Sidebar"), #selector(navigate(_:)), "s", [.control, .command]).target = self
        view.addItem(.separator())
        for (index, module) in windows.current.state.modules.enumerated() {
            let item = view.command(module.title, #selector(openModule(_:)), String(index + 1))
            item.representedObject = module.id
            item.target = self
        }
        view.addItem(.separator())
        view.command(String(localized: "Enter Full Screen"), #selector(NSWindow.toggleFullScreen(_:)), "f", [.control, .command])

        let window = bar.section(String(localized: "Window"))
        window.command(String(localized: "Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m")
        window.command(String(localized: "Zoom"), #selector(NSWindow.performZoom(_:)))
        window.addItem(.separator())
        window.command(String(localized: "Show Previous Tab"), #selector(NSWindow.selectPreviousTab(_:)), "\t", [.control, .shift])
        window.command(String(localized: "Show Next Tab"), #selector(NSWindow.selectNextTab(_:)), "\t", .control)
        window.command(String(localized: "Move Tab to New Window"), #selector(NSWindow.moveTabToNewWindow(_:)))
        window.command(String(localized: "Merge All Windows"), #selector(NSWindow.mergeAllWindows(_:)))
        window.addItem(.separator())
        window.command(String(localized: "Bring All to Front"), #selector(NSApplication.arrangeInFront(_:)))
        NSApp.windowsMenu = window
        NSApp.mainMenu = bar
    }
}

private extension NSMenu {
    /// Returns a submenu already attached to its parent so the system can manage Services and the window list.
    func section(_ title: String) -> NSMenu {
        let submenu = NSMenu(title: title)
        addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = submenu
        return submenu
    }

    /// By default, responders in the current window determine availability for everything except the app's own
    /// navigation.
    @discardableResult
    func command(
        _ title: String, _ action: Selector, _ key: String = "",
        _ modifiers: NSEvent.ModifierFlags = .command
    ) -> NSMenuItem {
        let item = addItem(withTitle: title, action: action, keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        return item
    }
}

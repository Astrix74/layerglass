// Native menu actions and keyboard events for the two-window timer only. Recheck the window's identity before each
// action and never reuse controls across windows.
import AppKit

extension ClientWindows {
    /// Checks that searches and menu actions always go to the designated key window of this process.
    static func focused(_ window: AXUIElement, in process: AXUIElement) -> Bool {
        guard process.value("AXFrontmost") as? Bool == true, let key = process.value("AXFocusedWindow") else { return false }
        return CFEqual(window, key)
    }

    /// Waits for the system to finish switching windows before sending keyboard events. The switch doesn't count toward
    /// the time from input to result.
    static func activate(_ window: AXUIElement, in process: AXUIElement) throws {
        if process.value("AXFrontmost") as? Bool != true {
            _ = AXUIElementSetAttributeValue(process, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
            try waitUntil("workspace foreground") { process.value("AXFrontmost") as? Bool == true }
        }
        if !focused(window, in: process) {
            guard AXUIElementPerformAction(window, kAXRaiseAction as CFString) == .success else { throw Check("raise window") }
            try waitUntil("workspace focus") { focused(window, in: process) }
        }
        Thread.sleep(forTimeInterval: 0.4)
    }

    /// Prefers the native menu under the current control. For a separate menu, accepts only a unique, enabled,
    /// full-title match that didn't exist before the click. Calls `begin` just before selecting the item so opening the
    /// menu and finding the item don't count.
    static func menuItem(
        _ title: String, from control: AXUIElement, window: AXUIElement, process: AXUIElement,
        begin: () -> Void = {}
    ) throws {
        let prior = process.menuMatches(title)
        guard control.value("AXEnabled") as? Bool == true else { throw Check("menu disabled") }
        guard focused(window, in: process) else { throw Check("menu lost focus") }
        guard AXUIElementPerformAction(control, kAXPressAction as CFString) == .success else { throw Check("open menu") }
        var choice: AXUIElement?
        var ambiguous = false
        try waitUntil("enabled menu item") {
            let local = control.menuMatches(title)
            let matches = local.isEmpty ? process.menuMatches(title) : local
            if matches.count > 1 {
                ambiguous = true
                return true
            }
            guard let match = matches.first, match.value("AXEnabled") as? Bool == true,
                !local.isEmpty || !prior.contains(where: { CFEqual(match, $0) })
            else { return false }
            choice = match
            return true
        }
        guard !ambiguous, let choice else { throw Check("ambiguous menu item") }
        guard choice.labels.contains(title), choice.value("AXEnabled") as? Bool == true else { throw Check("menu item changed") }
        guard focused(window, in: process) else { throw Check("menu target lost focus") }
        begin()
        guard AXUIElementPerformAction(choice, kAXPressAction as CFString) == .success else { throw Check("select menu item") }
    }

    /// Checks the app, key window, input focus and current query before sending a keystroke. These checks don't count
    /// against the time allowed for drawing after input.
    static func key(
        _ code: CGKeyCode, window: AXUIElement, process: AXUIElement, command: Bool = false,
        text: String = "", field: String? = nil, begin: () -> Void = {}
    ) throws {
        guard let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true),
            let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)
        else { throw Check("key event") }
        for event in [down, up] {
            event.flags = command ? .maskCommand : []
            if !text.isEmpty {
                let units = Array(text.utf16)
                event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            }
        }
        let editor = window.find("search:field")
        if let field {
            guard let editor, editor.value("AXFocused") as? Bool == true else { throw Check("editor lost focus") }
            guard editor.value("AXValue") as? String == field else { throw Check("unexpected editor text") }
        } else if !text.isEmpty || editor != nil {
            throw Check("unexpected key destination")
        }
        guard focused(window, in: process) else { throw Check("key target lost focus") }
        begin()
        down.post(tap: .cghidEventTap)
        up.post(tap: .cghidEventTap)
    }
}

private extension AXUIElement {
    /// Ignores hidden menus and duplicate references to the same item. Stops at the second match so it can't
    /// arbitrarily pick the first of several items with the same name.
    func menuMatches(_ title: String) -> [AXUIElement] {
        var matches = [AXUIElement]()
        func inspect(_ element: AXUIElement, depth: Int) {
            guard depth < 36, matches.count < 2 else { return }
            let role = element.value("AXRole") as? String
            if role == "AXMenuItem", element.labels.contains(title),
                element.value("AXHidden") as? Bool != true, !matches.contains(where: { CFEqual($0, element) })
            {
                matches.append(element)
            }
            if role == "AXMenuBar" || role == "AXScrollArea" || role == "AXOutline" { return }
            for child in element.value("AXChildren") as? [AXUIElement] ?? [] {
                inspect(child, depth: depth + 1)
            }
        }
        inspect(self, depth: 0)
        return matches
    }
}

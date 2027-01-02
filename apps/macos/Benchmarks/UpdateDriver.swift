// Acts for the user during update rehearsals and runs only in a virtual machine. It selects menu items, waits for text
// to appear in a window, presses buttons and reads window text. Each call from rehearse-update.mjs performs one step
// using `UpdateDriver <bundle ID> menu|press|wait|gone|texts [text]`.
import AppKit
import ApplicationServices

/// Retries one action and exits with a failure if it doesn't succeed within 20 seconds.
@main
struct UpdateDriver {
    /// Tries every 0.2 seconds because windows, menus and buttons take time to appear after launch.
    static func main() {
        let arguments = CommandLine.arguments
        guard guestRoot() != nil, arguments.count >= 3 else { exit(2) }
        let target = Target(identifier: arguments[1])
        let text = arguments.count > 3 ? arguments[3] : ""
        let deadline = Date().addingTimeInterval(20)
        while !target.perform(arguments[2], text) {
            guard Date() < deadline else { exit(1) }
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
    }
}

/// The target app, whose process is identified by its bundle identifier.
private struct Target {
    let identifier: String

    private var process: NSRunningApplication? { NSRunningApplication.runningApplications(withBundleIdentifier: identifier).last }
    private var element: AXUIElement? { process.map { AXUIElementCreateApplication($0.processIdentifier) } }
    private var windows: [AXUIElement] { element?.read("AXWindows") as? [AXUIElement] ?? [] }

    /// Tries once and returns whether the action succeeded.
    func perform(_ action: String, _ text: String) -> Bool {
        switch action {
        case "menu":
            guard let bar = element?.read("AXMenuBar") else { return false }
            return (bar as! AXUIElement).any { $0.press("AXMenuItem", named: text) }
        case "press": return windows.contains { $0.any { $0.press("AXButton", named: text) } }
        case "wait": return windows.contains { $0.any { $0.labels.contains { $0.contains(text) } } }
        case "gone": return process == nil
        case "texts":
            for window in windows {
                _ = window.any { element in
                    if !element.labels.isEmpty { print(element.labels.joined(separator: " | ")) }
                    return false
                }
            }
            return true
        default: exit(2)
        }
    }
}

private extension AXUIElement {
    /// Nonempty text from the title, content and description.
    var labels: [String] {
        ["AXTitle", "AXValue", "AXDescription"].compactMap { read($0) as? String }.filter { !$0.isEmpty }
    }

    /// Reads one attribute and returns nil if it's missing.
    func read(_ name: String) -> CFTypeRef? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(self, name as CFString, &value) == .success ? value : nil
    }

    /// Checks this element and its descendants, stopping at the first match.
    func any(_ matches: (AXUIElement) -> Bool) -> Bool {
        matches(self) || (read("AXChildren") as? [AXUIElement] ?? []).contains { $0.any(matches) }
    }

    /// Presses the control if it's enabled and named `name`. The press still counts if the app quits immediately before
    /// it can respond.
    func press(_ role: String, named name: String) -> Bool {
        guard read("AXRole") as? String == role, labels.contains(name), read("AXEnabled") as? Bool == true else { return false }
        return [.success, .cannotComplete].contains(AXUIElementPerformAction(self, kAXPressAction as CFString))
    }
}

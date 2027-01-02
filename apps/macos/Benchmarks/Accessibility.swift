// Only the standalone timer calls this code, inside a disposable Tart guest. It uses the Accessibility controls in
// System Settings and never reads or writes host preferences. Neither visible settings content nor screenshots leave
// the guest.
import AppKit

/// Runs each setup in a fresh process. The measurement process then reads all state back from the system.
enum GuestAccessibility {
    /// Profile checks the virtual machine, working directory and Accessibility permissions before calling this method.
    static func prepare(_ mode: String) throws {
        let workspace = NSWorkspace.shared
        let pane: String
        let control: String
        switch mode {
        case "--contrast":
            if workspace.accessibilityDisplayShouldIncreaseContrast { return }
            (pane, control) = ("Display", "AX_INCREASE_CONTRAST")
        case "--motion":
            if workspace.accessibilityDisplayShouldReduceMotion { return }
            (pane, control) = ("Motion", "AX_REDUCE_MOTION")
        case "--voice":
            if workspace.isVoiceOverEnabled { return }
            (pane, control) = ("VoiceOver", "AX_VOICEOVER_ENABLED")
        default: throw Check("unknown accessibility mode")
        }
        let settings = "com.apple.systempreferences"
        guard let url = URL(string: "x-apple.systempreferences:com.apple.Accessibility-Settings.extension"),
            workspace.open(url)
        else { throw Check("open guest settings") }
        defer {
            for app in NSRunningApplication.runningApplications(withBundleIdentifier: settings) { app.terminate() }
            settle(2)
        }
        settle(4)
        try waitUntil(pane) { press(pane, in: settings) }
        settle(1.5)
        try waitUntil(control) { press(control, in: settings) }
        settle(2)
        if mode == "--voice" {
            _ = press("Use VoiceOver", in: "com.apple.VoiceOverQuickstart")
            settle(2)
        }
    }

    /// Presses native buttons in the target window only by fixed identifier or static system name.
    private static func press(_ id: String, in bundle: String) -> Bool {
        guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundle).first else { return false }
        let process = AXUIElementCreateApplication(app.processIdentifier)
        func visit(_ element: AXUIElement, depth: Int) -> Bool {
            guard depth < 24 else { return false }
            let role = element.value("AXRole") as? String ?? ""
            if ["AXButton", "AXCheckBox", "AXSwitch"].contains(role),
                element.value("AXIdentifier") as? String == id || element.labels.contains(id)
            {
                return AXUIElementPerformAction(element, kAXPressAction as CFString) == .success
            }
            let children = element.value("AXChildren") as? [AXUIElement] ?? []
            return children.contains { visit($0, depth: depth + 1) }
        }
        let windows = process.value("AXWindows") as? [AXUIElement] ?? []
        return windows.contains { visit($0, depth: 0) }
    }

    /// Gives System Settings in the guest time to process events as it opens, rearranges its layout and quits. The
    /// final state is verified separately.
    private static func settle(_ seconds: TimeInterval) {
        RunLoop.current.run(until: Date(timeIntervalSinceNow: seconds))
    }
}

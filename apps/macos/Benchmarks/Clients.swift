// Standalone two-window timer. The original window stays on Claude Code while the new window switches between two
// OpenCode installations. Only the process in the current Tart run receives native Accessibility actions and keyboard
// events. The host receives only action names, round numbers and latencies.
import AppKit

/// The two tools' MCP server names share only a prefix. A search ends only when the corresponding window selects its
/// own tool's result.
enum ClientWindows {
    /// Uses the same package metadata as ConfigurationPickerTests. The synthetic entry point serves only for discovery
    /// and never runs.
    static func fixture(write: (String, String) throws -> Void) throws {
        try write(
            "Applications/OpenCode.app/Contents/Info.plist",
            #"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>OpenCode</string><key>CFBundleShortVersionString</key><string>1.2.3</string></dict></plist>"#
        )
        try write("Applications/OpenCode.app/Contents/MacOS/OpenCode", "fixture")
        try write(".npm-global/lib/node_modules/@opencode/cli/package.json", #"{"name":"@opencode/cli","version":"2.1.0"}"#)
        try write(".config/opencode/opencode.json", #"{"mcp":{"servers":{"trialblue":{"type":"local","command":["fixture"]}}}}"#)
        try write(".config/opencode/tui.json", #"{"theme":"distinctterminal"}"#)
    }

    /// The channel name in the toolbar doesn't identify the target on its own. The menu must list both the version and
    /// the fixture's actual installation path.
    private enum Client: String {
        case desktop = "macOS"
        case terminal = "npm"

        /// The actual client details shown on the Overview card after selection.
        var summary: String { self == .desktop ? "macOS · 1.2.3" : "npm · 2.1.0" }

        /// Matches only the target installation's full entry once the native menu opens.
        var entry: String {
            let location = self == .desktop ? "~/Applications/OpenCode.app" : "~/.npm-global/lib/node_modules/@opencode/cli"
            return "\(summary) · \(location)"
        }

        /// Checks the target frame only after the snapshot changes and the toolbar is enabled again.
        func overview(in window: AXUIElement) -> AXUIElement? {
            guard window.find("toolbar:clients")?.value("AXEnabled") as? Bool == true,
                let card = window.find("overview:openCode"), card.labels.contains(where: { $0.contains(summary) })
            else { return nil }
            return card
        }
    }

    /// Sets up two independent capture streams first. Each action has one warmup round followed by 30 timed rounds.
    /// Results stay separate from the single-window interaction measurements.
    static func run(original: AXUIElement, process: AXUIElement, pid: pid_t, originalFrames: WindowFrames) throws {
        // Capture authorization and the first subscription may briefly take focus. Reactivate and verify the original
        // window before creating the second one.
        try activate(original, in: process)
        let first = try original.bounds()
        guard first.size == CGSize(width: 1280, height: 800) else {
            throw Check("initial geometry \(Int(first.width)) x \(Int(first.height))")
        }
        guard focused(original, in: process) else { throw Check("initial focus") }
        try key(45, window: original, process: process, command: true) // ⌘N
        var opened: AXUIElement?
        try waitUntil("new workspace") {
            let windows = (process.value("AXWindows") as? [AXUIElement] ?? []).filter { $0.find("settings:open") != nil }
            guard windows.count == 2, let next = windows.first(where: { !CFEqual(original, $0) }),
                focused(next, in: process), next.find("overview:claudeCode") != nil
            else { return false }
            opened = next
            return true
        }
        guard let second = opened else { throw Check("new workspace absent") }
        try menuItem("OpenCode", from: second.expect("toolbar:tools"), window: second, process: process)
        try waitUntil("desktop installed") { Client.desktop.overview(in: second) != nil }
        let frame = try second.bounds()
        guard frame.size == first.size else {
            throw Check("second geometry \(Int(frame.width)) x \(Int(frame.height))")
        }
        guard abs(frame.minX - first.minX) > 1 || abs(frame.minY - first.minY) > 1 else {
            throw Check("new window obscures original")
        }
        guard try original.bounds() == first else { throw Check("first window changed") }
        let frames = WindowFrames()
        defer { frames.stop() }
        // Wait for the page to settle after switching to OpenCode before recording the card's position.
        Thread.sleep(forTimeInterval: 0.5)
        let card = try second.expect("overview:openCode")
        try frames.attach(to: pid, matching: frame, clientRow: relativeBounds(card, in: second))
        Thread.sleep(forTimeInterval: 1)
        guard Client.desktop.overview(in: second) != nil, focused(second, in: process) else { throw Check("desktop reference lost") }
        try frames.rememberClient("client:macOS")
        for index in 0...30 {
            try autoreleasepool {
                guard try second.bounds() == frame, try original.bounds() == first else { throw Check("workspace moved") }
                try step("client:npm", index) {
                    try switchClient(from: .desktop, to: .terminal, in: second, process: process, frames: frames, index: index)
                }
                try step("query:openCode", index) {
                    try search(second, other: original, process: process, frames: frames, index: index, openCode: true)
                }
                if index == 0 {
                    try step("source:npm", index) { try verifyTerminalSource(in: second, process: process, expected: true) }
                }
                try step("query:claudeCode", index) {
                    try search(original, other: second, process: process, frames: originalFrames, index: index, openCode: false)
                }
                try step("client:macOS", index) {
                    try switchClient(from: .terminal, to: .desktop, in: second, process: process, frames: frames, index: index)
                }
                if index == 0 {
                    try step("source:macOS", index) { try verifyTerminalSource(in: second, process: process, expected: false) }
                }
                guard original.find("overview:claudeCode") != nil, original.find("toolbar:clients") == nil
                else { throw Check("original scope changed") }
            }
        }
    }

    /// Reports only the predefined action ID, round number and checkpoint on failure. Omits window and menu contents,
    /// paths and configuration data.
    private static func step(_ name: String, _ index: Int, _ action: () throws -> Void) throws {
        do { try action() } catch let check as Check { throw Check("\(name) \(index) \(check)") } catch {
            throw Check("\(name) \(index) unexpected native error")
        }
    }

    /// As with single-window tool selection, measures from the moment the menu item is selected until the new version
    /// text appears.
    private static func switchClient(
        from: Client, to: Client, in window: AXUIElement, process: AXUIElement,
        frames: WindowFrames, index: Int
    ) throws {
        try activate(window, in: process)
        guard from.overview(in: window) != nil, let menu = window.find("toolbar:clients") else { throw Check("old client") }
        try menuItem(to.entry, from: menu, window: window, process: process) { frames.begin() }
        Thread.sleep(forTimeInterval: 0.65)
        var target: AXUIElement?
        try waitUntil("client version") {
            target = to.overview(in: window)
            if target == nil { frames.missingTarget() }
            return target != nil
        }
        guard let target else { throw Check("new client card absent") }
        guard focused(window, in: process) else { throw Check("client lost focus") }
        guard from.overview(in: window) == nil else { throw Check("old client still present") }
        try frames.settleClient()
        if index == 0 && to == .terminal { try frames.rememberClient("client:npm") }
        try frames.end("client:\(to.rawValue)", index, match: relativeBounds(target, in: window))
    }

    /// Activates the window and opens the search field before timing input. Checks results only in the current window.
    /// The other window must stay scoped to a different tool.
    private static func search(
        _ window: AXUIElement, other: AXUIElement, process: AXUIElement, frames: WindowFrames,
        index: Int, openCode: Bool
    ) throws {
        try activate(window, in: process)
        let label = openCode ? "OpenCode" : "Claude Code"
        let foreign = openCode ? "Claude Code" : "OpenCode"
        let expectedName = openCode ? "trialblue" : "trialgreen"
        let foreignName = openCode ? "trialgreen" : "trialblue"
        let metric = openCode ? "query:openCode" : "query:claudeCode"
        guard window.find("toolbar:tools")?.labels.contains(label) == true else { throw Check("active search scope") }
        try key(40, window: window, process: process, command: true) // ⌘K
        try waitUntil("search focus") { window.find("search:field")?.value("AXFocused") as? Bool == true }
        Thread.sleep(forTimeInterval: 0.4)
        guard focused(window, in: process), window.find("search:field")?.value("AXValue") as? String == "" else {
            throw Check("uncleared search")
        }
        try key(17, window: window, process: process, text: "trial", field: "") { frames.begin(query: true) }
        Thread.sleep(forTimeInterval: 0.65)
        var target: AXUIElement?
        try waitUntil("scoped match") {
            target = window.firstRole("AXButton") {
                $0.value("AXSelected") as? Bool == true
                    && $0.labels.contains { $0.hasPrefix("\(expectedName), ") && $0.hasSuffix(", \(label)") }
            }
            if target == nil { frames.missingTarget() }
            return target != nil
        }
        guard let target, focused(window, in: process) else { throw Check("search lost focus") }
        guard window.find("search:field")?.value("AXValue") as? String == "trial" else { throw Check("query text mismatch") }
        guard
            window.firstRole(
                "AXButton",
                where: { element in
                    element.labels.contains { $0.contains(foreignName) || $0.hasSuffix(", \(foreign)") }
                }) == nil
        else { throw Check("foreign search result") }
        guard other.find("search:field") == nil else { throw Check("search leaked into other window") }
        guard other.find("toolbar:tools")?.labels.contains(foreign) == true else { throw Check("other tool changed") }
        try frames.end(metric, index, match: relativeBounds(target, in: window))
        try key(53, window: window, process: process, field: "trial") // Escape
        try waitUntil("search closed") { window.find("search:field") == nil }
    }

    /// Checks during warmup that only the CLI can find the terminal file's contents. Withholds results if Overview
    /// shows the right version but the source hasn't changed.
    private static func verifyTerminalSource(in window: AXUIElement, process: AXUIElement, expected: Bool) throws {
        try activate(window, in: process)
        try key(40, window: window, process: process, command: true)
        try waitUntil("source query focus") { window.find("search:field")?.value("AXFocused") as? Bool == true }
        let marker = "distinctterminal"
        try key(17, window: window, process: process, text: marker, field: "")
        try waitUntil("terminal-only source") {
            guard window.find("search:field")?.value("AXValue") as? String == marker else { return false }
            let result = window.firstRole("AXButton") { $0.labels.contains(where: { $0.contains(marker) }) }
            if expected { return result != nil }
            return result == nil && window.firstRole("AXStaticText", where: { $0.labels.contains("No matches") }) != nil
        }
        try key(53, window: window, process: process, field: marker)
        try waitUntil("source query closed") { window.find("search:field") == nil }
    }

    /// Converts the target control's bounds to coordinates in its own window. Rejects controls outside that window.
    private static func relativeBounds(_ target: AXUIElement, in window: AXUIElement) throws -> CGRect {
        let host = try window.bounds()
        let rect = try target.bounds()
        guard host.contains(rect) else { throw Check("offscreen target") }
        return rect.offsetBy(dx: -host.minX, dy: -host.minY)
    }

}

private extension AXUIElement {
    /// Traverses only the specified process or window, checking control types and expected synthetic text at each
    /// level.
    func firstRole(_ role: String, depth: Int = 0, where matches: (AXUIElement) -> Bool) -> AXUIElement? {
        guard depth < 36 else { return nil }
        if value("AXRole") as? String == role, matches(self) { return self }
        for child in value("AXChildren") as? [AXUIElement] ?? [] {
            if let result = child.firstRole(role, depth: depth + 1, where: matches) { return result }
        }
        return nil
    }
}

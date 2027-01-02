// Prepares samples in the virtual machine's temporary directory, launches the app under test and selects measurements
// from the arguments.
import AppKit

/// Operates on an isolated sample. Fails immediately if system permissions are missing, without prompting for access.
@main enum Profile {
    /// Runs one measurement and identifies the step if it fails.
    @MainActor static func main() {
        do { try measure() } catch {
            fputs("Benchmark failed \(error)\n", stderr)
            exit(1)
        }
    }

    /// Creates samples only in this run's isolated directory on the virtual Mac. Callers can't specify the home folder
    /// or executable.
    @MainActor private static func measure() throws {
        if CommandLine.arguments.dropFirst().first == "--check-frames" {
            try WindowFrames.checkSearchTiming()
            return
        }
        guard let root = guestRoot() else { throw Check("invalid guest directory") }
        guard AXIsProcessTrusted() else { throw Check("requires guest accessibility") }
        let mode = CommandLine.arguments.dropFirst().first
        #if OBSERVATION_PROBE
        if mode == "--native-observers" {
            try ObservationProbe.run()
            return
        }
        #endif
        if let mode, ["--contrast", "--motion", "--voice"].contains(mode) {
            try GuestAccessibility.prepare(mode)
            return
        }
        let accessibility = mode == "--accessibility"
        if accessibility {
            let system = NSWorkspace.shared
            guard system.accessibilityDisplayShouldIncreaseContrast, system.accessibilityDisplayShouldReduceMotion,
                system.isVoiceOverEnabled
            else { throw Check("guest accessibility options inactive") }
            fputs("Guest contrast, reduce motion and VoiceOver enabled\n", stderr)
        }
        // Run the full measurement with only Reduce Motion enabled. The runner script turns it on in the guest first.
        if mode == "--reduced", !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            throw Check("guest reduce motion inactive")
        }
        // The control window provides three comparisons. `--control` measures cold launches, `--reference` measures
        // tool and kind switching, and `--scroll-reference` measures scrolling.
        let scrolling = mode == "--scroll" || mode == "--scroll-reference"
        let reference = mode == "--reference" || mode == "--scroll-reference"
        let control = mode == "--control" || reference
        let cold = mode == "--cold" || mode == "--control"
        // Separately measure the first write after the user has been away from the keyboard for a while. Exclude the
        // idle interval from refresh time.
        let cadence = mode == "--cadence"
        let scale = cadence ? 24 : scrolling ? Scrolling.rows : mode.flatMap(Int.init)
        if let scale, ![24, 250, 750].contains(scale) { throw Check("scale") }
        let home = root.appendingPathComponent(reference ? "Sample-reference" : scale.map { "Sample-\($0)" } ?? "Sample")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: false)
        let settings = home.appendingPathComponent(".claude/settings.json")
        func write(_ relative: String, _ text: String) throws {
            let url = home.appendingPathComponent(relative)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: url)
        }
        try write(".claude/settings.json", "{}")
        try write(
            ".claude/CLAUDE.md",
            (cold || scale != nil)
                ? "Sample" : "# Sample\n\nCheck the documentation before changing a setting.\nKeep the project instructions in this file.\n"
        )
        try write(".codex/AGENTS.md", "Sample")
        try write(".codex/config.toml", "model = \"gpt-5.5\"")
        let service = mode == "--clients" ? "trialgreen" : "trial"
        try write(".claude.json", #"{"mcpServers":{"\#(service)":{"type":"http","url":"https://example.invalid/mcp"}}}"#)
        for n in 1...(scale ?? 24) {
            try write(".claude/skills/sample-\(n)/SKILL.md", "---\nname: sample-\(n)\ndescription: Sample \(n)\n---\n# \(n)")
        }
        if mode == "--clients" { try ClientWindows.fixture(write: write) }
        let app = Process()
        app.executableURL = root.appendingPathComponent(
            "\(control ? "Control.app" : "Release/Layerglass.app")/Contents/MacOS/\(control ? "Control" : "Layerglass")")
        app.environment = ["HOME": home.path, "CFFIXED_USER_HOME": home.path, "PATH": "/usr/bin:/bin"]
        app.arguments = [
            "-ApplePersistenceIgnoreState", "YES", "-AppleLanguages", "(en)",
            "-NSWindow Frame main", "320 200 1280 800 0 0 1920 1200",
        ]
        if mode == "--translated" {
            app.arguments = ["-x86_64", app.executableURL!.path] + (app.arguments ?? [])
            app.executableURL = URL(fileURLWithPath: "/usr/bin/arch")
        }
        app.standardOutput = FileHandle.nullDevice
        app.standardError = FileHandle.nullDevice
        let start = ProcessInfo.processInfo.systemUptime
        try app.run()
        defer {
            if app.isRunning { app.terminate() }
            if (try? waitUntil("application exit", ready: { !app.isRunning })) == nil {
                if app.isRunning { kill(app.processIdentifier, SIGKILL) }
                fputs("Benchmark failed application exit\n", stderr)
                exit(1)
            }
        }
        let pid = app.processIdentifier
        let process = AXUIElementCreateApplication(pid)
        var host: AXUIElement?
        try waitUntil("window") {
            host = (process.value("AXWindows") as? [AXUIElement])?.first
            return host != nil
        }
        guard let window = host else { throw Check("missing window") }
        let created = ProcessInfo.processInfo.systemUptime
        // Process launches the executable directly without the foreground handoff a Dock launch provides. Both groups
        // request activation within the same timed interval and still wait for the system to confirm foreground status.
        // The activation request doesn't restart the timer.
        if cold {
            _ = AXUIElementSetAttributeValue(process, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
        }
        // The window may appear before the tools. Treat the window as interactive as soon as the tool picker button is
        // enabled. Check only that state so an actual tool switch doesn't interfere with the Overview measurement for
        // this launch.
        try waitUntil("enabled tool") {
            // Both the app and control use a system toolbar exposed as AXToolbar. Query only that subtree to avoid
            // scanning the body element by element across processes. This also prevents a configuration item or menu
            // with the same name, or a control still waiting to join the toolbar, from ending the measurement early.
            let children = window.value("AXChildren") as? [AXUIElement] ?? []
            guard let toolbar = children.first(where: { $0.value("AXRole") as? String == "AXToolbar" }),
                let tool = toolbar.find("toolbar:tools")
            else { return false }
            return tool.value("AXRole") as? String == "AXPopUpButton" && tool.labels.contains("Claude Code")
                && tool.value("AXEnabled") as? Bool == true
                && (!cold || process.value("AXFrontmost") as? Bool == true)
        }
        let interactive = ProcessInfo.processInfo.systemUptime
        _ = try window.expect("overview:claudeCode")
        let ready = ProcessInfo.processInfo.systemUptime
        if cold {
            // Check the size after both endpoints to keep the extra accessibility queries out of the measurements.
            let size = try window.bounds().size
            guard size == CGSize(width: 1280, height: 800) else { throw Check("cold window size") }
            // Recheck the foreground window and fixture contents immediately after recording the endpoints. A
            // placeholder Overview, an incomplete scan or a wrong path invalidates the sample.
            guard process.value("AXFrontmost") as? Bool == true else { throw Check("cold lost focus") }
            if !control {
                guard
                    window.find("overview:health:claudeCode")?.labels.contains(where: {
                        $0.hasSuffix("No issues found in checked sources")
                    }) == true, window.find("kind:skills")?.labels.contains("24") == true
                else {
                    throw Check("cold overview does not match the isolated fixture")
                }
            }
            print("window", (created - start) * 1000)
        }
        print("launch", (interactive - start) * 1000, (ready - start) * 1000)
        fflush(stdout)
        guard !cold else { return }
        NSRunningApplication(processIdentifier: pid)?.activate(options: [.activateAllWindows])
        _ = AXUIElementSetAttributeValue(process, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
        try waitUntil("foreground") { process.value("AXFrontmost") as? Bool == true }
        if scrolling {
            Thread.sleep(forTimeInterval: 2)
            try Scrolling.run(window: window, process: process)
            return
        }
        let frames = WindowFrames()
        try frames.attach(to: pid)
        defer { frames.stop() }
        Thread.sleep(forTimeInterval: 2)
        if mode == "--clients" {
            try ClientWindows.run(original: window, process: process, pid: pid, originalFrames: frames)
            return
        }
        if let scale {
            try refreshScale(window: window, settings: settings, amount: scale, frames: frames, cadence: cadence)
            return
        }
        // Grouped diagnostics reuse the same actions on a real window. Complete two rounds first, then check live
        // allocations for each action after returning to Overview. These samples stay out of the interaction P95 and
        // one-hour stability reports.
        if mode == "--isolate" {
            for index in 0..<2 {
                try autoreleasepool {
                    try exercise(window, pid: pid, index: index, frames: frames, settings: settings, objects: false)
                }
            }
            for group in Operation.groups {
                for index in 0..<4 {
                    try autoreleasepool {
                        try exercise(
                            window, pid: pid, index: index, frames: frames, settings: settings,
                            objects: false, only: group)
                    }
                    Thread.sleep(forTimeInterval: 0.4)
                    try sampleObjects(pid, after: group.rawValue, index: index)
                }
            }
            return
        }
        let objects = mode == "--objects"
        for index in 0...((mode == "--translated" || accessibility) ? 0 : objects ? 3 : 30) {
            try autoreleasepool {
                try exercise(
                    window, pid: pid, index: index, frames: frames, settings: settings, objects: objects,
                    only: reference ? .reference : nil)
            }
        }
    }
}

// profile-mac launches this separately after the scale tests. It links the Release core and Swift interface from the
// same build and reuses synthetic samples left by the closed window. It measures the time from a change on disk until
// the probe retrieves the report and scopes through the window's API without instrumenting the production app.
import Darwin
import Foundation

/// The watcher thread only wakes the measurement process. It retains neither the snapshot nor the core.
private final class Notice: ChangeListener {
    /// Each round consumes one effective change.
    let received = DispatchSemaphore(value: 0)

    /// The core calls this after scanning and determining what changed.
    func changed() { received.signal() }
}

/// Runs one warmup in a separate process for each size. Each write contains only fixed synthetic settings.
@main private enum Publication {
    /// Reports only the predefined stage and omits the home folder and sample contents.
    private static func fail(_ stage: String) -> Never {
        FileHandle.standardError.write(Data("Publication failed \(stage)\n".utf8))
        exit(1)
    }

    /// Distinguishes the two passive waits from the control that explicitly requests a scan. The explicit request
    /// serves only to diagnose event delivery delays.
    private enum Trigger: String { case regular = "1s", idle = "15s", requested = "15s-requested" }

    /// Accepts only directories the timer created in the isolated guest. Rechecks file counts and diagnostics to reject
    /// missed events or delayed results from the previous round.
    static func main() throws {
        if CommandLine.arguments.dropFirst().elementsEqual(["clients"]) {
            try measureClients()
            return
        }
        guard let root = guestRoot(),
            CommandLine.arguments.count == 3, let amount = Int(CommandLine.arguments[1]), [24, 250, 750].contains(amount),
            let trigger = Trigger(rawValue: CommandLine.arguments[2]), trigger == .regular || amount == 24
        else { fail("guest") }
        let folder = "Sample-\(amount)"
        let home = root.appendingPathComponent(folder)
        let file = home.appendingPathComponent(".claude/settings.json")
        let expected = root.resolvingSymlinksInPath().appendingPathComponent(folder).appendingPathComponent(".claude/settings.json")
        // Each group makes 31 writes including warmup, alternating between valid and broken settings. The final write
        // in each group sets the initial state for the next.
        let initiallyBroken = trigger != .idle
        guard ProcessInfo.processInfo.environment["HOME"] == home.path,
            file.resolvingSymlinksInPath().path == expected.path,
            try Data(contentsOf: file) == Data((initiallyBroken ? "{" : "{}").utf8)
        else { fail("fixture") }
        let core = try Core(volumes: mountedVolumesForApp(), clients: [:])
        let begin = ProcessInfo.processInfo.systemUptime
        let initial = try core.scan()
        let scanned = ProcessInfo.processInfo.systemUptime
        guard initial.setupView(shown: []).scopes.first(where: { $0.tool == .claudeCode })?.diagnostics.count == (initiallyBroken ? 1 : 0)
        else { fail("initial diagnostic") }
        let listener = Notice()
        _ = core.watch(listener: listener)
        print("scan", amount, (scanned - begin) * 1000)
        for round in 0...30 {
            try autoreleasepool {
                // Keep the interval between actions fixed. A 15-second wait approximates one round of window
                // interaction, though this run has no window, frame capture or input.
                Thread.sleep(forTimeInterval: trigger == .regular ? 1 : 15)
                let broken = initiallyBroken != round.isMultiple(of: 2)
                let data = Data((broken ? "{" : "{}").utf8)
                let started = ProcessInfo.processInfo.systemUptime
                try data.write(to: file, options: .atomic)
                // Only the control group requests a full reread on the same core queue after replacement. Exclude the
                // result from automatic file refresh measurements.
                if trigger == .requested { core.lookAgain() }
                guard listener.received.wait(timeout: .now() + 10) == .success else { fail("notification") }
                let notified = ProcessInfo.processInfo.systemUptime
                let update = try core.update(shown: [])
                let updated = ProcessInfo.processInfo.systemUptime
                guard let report = update.snapshot.windowReport() else { fail("report") }
                let delivered = ProcessInfo.processInfo.systemUptime
                let view = update.snapshot.setupView(shown: [])
                let ready = ProcessInfo.processInfo.systemUptime
                // Include the Swift index for the same candidate in the timing breakdown so preparing the source tree
                // doesn't count as window drawing time.
                let index = ReportIndex(report: report, scopes: view.scopes)
                let indexed = ProcessInfo.processInfo.systemUptime
                let selected = index.selected[.claudeCode]
                guard let setup = report.tools.first(where: { $0.id == .claudeCode })?.setups.first(where: { $0.id == selected }),
                    let source = index.sources[.claudeCode], source.home == setup.home,
                    source.folders.reduce(0, { $0 + $1.tree.count }) == setup.files.count,
                    setup.kinds.first(where: { $0.id == .skills })?.items.count == amount,
                    view.scopes.first(where: { $0.tool == .claudeCode })?.diagnostics.count == (broken ? 1 : 0)
                else { fail("published snapshot") }
                print(
                    "publish", amount, round, (notified - started) * 1000, (updated - notified) * 1000,
                    (delivered - updated) * 1000, (ready - delivered) * 1000, (indexed - ready) * 1000)
            }
        }
    }

    /// Reuses the same temporary fixtures after window measurements. Runs the same bridge version first without a
    /// watcher and then with one, creating a separate core for each group. Neither duration can be subtracted directly
    /// from display time.
    private static func measureClients() throws {
        guard let root = guestRoot(),
            ProcessInfo.processInfo.environment["HOME"] == root.appendingPathComponent("Sample").path
        else { fail("client guest") }
        for watching in [false, true] {
            let core = try Core(volumes: mountedVolumesForApp(), clients: [:])
            defer { core.finishWatching() }
            let first = try core.scan()
            guard let tool = first.windowReport()?.tools.first(where: { $0.id.description == "openCode" })?.id,
                let entries = first.setupView(shown: []).installations.first(where: { $0.name == "OpenCode" })?.clients,
                entries.count == 2, entries[0].desktop, !entries[1].desktop
            else { fail("client fixture") }
            if watching { _ = core.watch(listener: Notice()) }
            for round in 0...30 {
                for entry in entries.reversed() {
                    try autoreleasepool {
                        let started = ProcessInfo.processInfo.systemUptime
                        let next = try core.selectClient(tool: tool, id: entry.id)
                        let selected = ProcessInfo.processInfo.systemUptime
                        guard let report = next.windowReport() else { fail("client report") }
                        let view = next.setupView(shown: [])
                        let index = ReportIndex(report: report, scopes: view.scopes)
                        let ready = ProcessInfo.processInfo.systemUptime
                        guard view.installations.first(where: { $0.name == "OpenCode" })?.clients.first?.id == entry.id,
                            index.selected[tool] != nil
                        else { fail("published client") }
                        let target = entry.desktop ? "desktop" : "cli"
                        print(
                            watching ? "watched" : "plain", target, round, (selected - started) * 1000,
                            (ready - selected) * 1000)
                    }
                }
            }
        }
    }
}

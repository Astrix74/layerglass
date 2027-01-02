// The updater is a small app inside Layerglass.app. When the user chooses "Check for Updates…", the main app launches
// it to check online, download the update, verify the signature, and install the new version. This keeps the main app
// offline and lets it retain library validation without having to load Sparkle. Sparkle supports updating an app from
// another program. https://sparkle-project.org/documentation/bundles/
import AppKit
import Sparkle

/// Checks once and quits. Sparkle displays the windows for checking, downloading, and installing updates.
@main
@MainActor
final class UpdaterApp: NSObject, NSApplicationDelegate, SPUUpdaterDelegate {
    private var updater: SPUUpdater?

    /// Starts the updater and keeps its delegate alive while it runs.
    static func main() {
        let controller = UpdaterApp()
        let app = NSApplication.shared
        app.delegate = controller
        withExtendedLifetime(controller) { app.run() }
    }

    /// Sparkle reads the update URL, public key, and switches from the main app's Info.plist.
    func applicationDidFinishLaunching(_ notification: Notification) {
        guard let app = Self.layerglass else { return NSApp.terminate(nil) }
        let windows = SPUStandardUserDriver(hostBundle: app, delegate: nil)
        let updater = SPUUpdater(hostBundle: app, applicationBundle: app, userDriver: windows, delegate: self)
        self.updater = updater
        do {
            try updater.start()
            updater.checkForUpdates()
        } catch {
            NSApp.activate()
            NSAlert(error: error).runModal()
            NSApp.terminate(nil)
        }
    }

    /// Brings the existing window to the front if the user requests another check while one is running.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        updater?.checkForUpdates()
        return false
    }

    /// Ends the cycle when no update is available, the user chooses to wait, an error occurs, or installation finishes.
    func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        NSApp.terminate(nil)
    }

    /// The Layerglass bundle containing this updater. When run separately, the updater has no app to update.
    private static var layerglass: Bundle? {
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        guard let bundle = Bundle(url: app), let identifier = bundle.bundleIdentifier,
            Bundle.main.bundleIdentifier == identifier + ".updater"
        else { return nil }
        return bundle
    }
}

// The "Check for Updates…" menu command opens the bundled updater to check for, download and install updates. The main
// app doesn't use the network. See apps/macos/Updater.

import AppKit

extension LayerglassApp {
    /// Checks once each time the user selects this command and makes no requests otherwise. The updater uses the main
    /// app's current language.
    @objc func checkForUpdates() {
        let updater = Bundle.main.bundleURL.appending(path: "Contents/Helpers/Layerglass Updater.app")
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.addsToRecentItems = false
        configuration.arguments = ["-AppleLanguages", "(\(Bundle.main.preferredLocalizations.first ?? "en"))"]
        NSWorkspace.shared.openApplication(at: updater, configuration: configuration) { _, error in
            guard let error else { return }
            Task { @MainActor in NSAlert(error: error).runModal() }
        }
    }
}

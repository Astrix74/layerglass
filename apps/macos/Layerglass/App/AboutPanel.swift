// The system About window lists bundled third-party packages and their full licenses at the bottom. The list comes from
// ThirdPartyLicenses.txt in the app bundle, generated from Cargo.lock by `pnpm licenses:update`.

import AppKit

extension LayerglassApp {
    /// Opens the system About window. The system reads the icon, name, version and copyright from Info.plist. Only the
    /// license list comes from here. If the bundle lacks the list, the window opens normally without that section.
    @objc func showAbout() {
        guard let url = Bundle.main.url(forResource: "ThirdPartyLicenses", withExtension: "txt"),
            let licenses = try? String(contentsOf: url, encoding: .utf8)
        else { return NSApp.orderFrontStandardAboutPanel(nil) }
        // Attributed text defaults to black without an explicit color, making it hard to read in Dark Mode.
        let credits = NSAttributedString(
            string: licenses,
            attributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize), .foregroundColor: NSColor.labelColor])
        NSApp.orderFrontStandardAboutPanel(options: [.credits: credits])
    }
}

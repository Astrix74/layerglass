// Opens the system About window from the app menu and checks that the bundled license list is readable there.

import XCTest

final class AboutPanelTests: XCTestCase {
    /// The bundled Rust crates require copyright notices on redistribution. Users must be able to find them in the
    /// interface.
    @MainActor func testTheAboutPanelListsBundledLicenses() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(app.buttons["overview:claudeCode"].waitForExistence(timeout: 20))
        app.menuBars.menuBarItems["Layerglass"].click()
        app.menuItems["About Layerglass"].firstMatch.click()
        let licenses = app.showing("It includes the following open source packages")
        XCTAssertTrue(licenses.waitForExistence(timeout: 5))
        XCTAssertTrue(app.showing("Permission is hereby granted, free of charge").exists)
        keepScreenshot(of: app.dialogs.firstMatch.exists ? app.dialogs.firstMatch : app, "about")
    }
}

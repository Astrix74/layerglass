// Runs the system accessibility audit on every page to check contrast, hit areas, descriptions, available actions, and
// parent-child relationships. Each page's own tests check the names, roles, and keyboard behavior of its main actions.

import AppKit
import XCTest

final class AccessibilityTests: XCTestCase {
    /// The time limit for the initial scan and for each page to appear.
    let patience: TimeInterval = 20

    /// Finds a control by ID in the full accessibility tree.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Controls that need descriptions. The system creates containers such as split views, toolbars, and lists.
    /// VoiceOver goes straight to their contents.
    private static let described: Set<XCUIElement.ElementType> = [
        .button, .checkBox, .disclosureTriangle, .image, .link, .menuButton, .popUpButton, .slider, .staticText, .switch,
        .textField,
    ]

    /// Audits the current page and reports issues as test failures. When given a `window`, checks only its contents
    /// because the system dims text in windows behind it.
    @MainActor
    private func audit(_ app: XCUIApplication, in window: XCUIElement? = nil) throws {
        let area = window?.frame
        try app.performAccessibilityAudit(for: [.contrast, .hitRegion, .sufficientElementDescription, .action]) { issue in
            guard let element = issue.element else { return false }
            if let area, !area.contains(element.frame) { return true }
            switch issue.auditType {
            case .contrast: return Self.isReadable(element)
            case .sufficientElementDescription: return !Self.described.contains(element.elementType)
            // The audit misses the action that opens system pop-up and menu buttons. The accessibility "Press" action
            // has opened these controls on both macOS 26 and 27. On macOS 26, the tool picker sometimes takes the
            // selected item's ID.
            case .action:
                let menus = ["toolbar:tools", "session:filter", "setup:menu"]
                return [.menuButton, .popUpButton].contains(element.elementType)
                    && (menus.contains(element.identifier) || element.identifier.hasPrefix("tool:"))
            default: return false
            }
        }
    }

    /// Rechecks contrast against actual window pixels because the audit can flag small text incorrectly. Requires a
    /// contrast ratio of at least 4.5:1 for WCAG AA. Missing or translucent pixels leave the failure in place. Skips
    /// labels with at most one character. A single digit has too few strokes for a reliable measurement, so the row
    /// title serves as a proxy for counts in the same color.
    @MainActor
    private static func isReadable(_ element: XCUIElement) -> Bool {
        guard element.elementType == .staticText else { return false }
        let text = element.value as? String ?? element.label
        guard text.count > 1 else { return true }
        guard let pixels = NSBitmapImageRep(data: element.screenshot().pngRepresentation),
            let ratio = labelContrast(pixels, dense: CGFloat(pixels.pixelsWide) > element.frame.width * 1.5)
        else { return false }
        print("Contrast", text, ratio)
        return ratio >= 4.5
    }

    /// Calculates the contrast between solid single-color text and its background using relative luminance in linear
    /// sRGB. The standard compares the specified colors and excludes stroke edges lightened by antialiasing
    /// (https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html). Divides the row horizontally into four
    /// sections and uses each section's median luminance as the background. Samples the stroke pixels one eighth of the
    /// way down from highest contrast and takes the lowest result across the four sections so a few dark pixels or an
    /// icon can't stand in for the whole line. On a 1x display (`dense` is false), small strokes don't fill a pixel, so
    /// it uses the highest-contrast pixel in the entire row. Antialiasing reduces the contrast of single-color strokes.
    /// For mixed colors this picks the highest contrast, so the 2x test must catch lower-contrast text.
    private static func labelContrast(_ pixels: NSBitmapImageRep, dense: Bool) -> CGFloat? {
        // Very narrow text can't be split into four sections. A 1x display uses the whole row and has no such
        // limitation.
        guard !dense || pixels.pixelsWide > pixels.pixelsHigh, pixels.pixelsHigh > 0 else { return nil }
        func linear(_ value: CGFloat) -> CGFloat {
            value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4)
        }
        var ratios = [CGFloat]()
        let parts = dense ? 4 : 1
        for part in 0..<parts {
            var luminance = [CGFloat]()
            for x in (part * pixels.pixelsWide / parts)..<((part + 1) * pixels.pixelsWide / parts) {
                for y in 0..<pixels.pixelsHigh {
                    guard let rgb = pixels.colorAt(x: x, y: y)?.usingColorSpace(.sRGB),
                        rgb.alphaComponent == 1
                    else { return nil }
                    luminance.append(
                        0.2126 * linear(rgb.redComponent) + 0.7152 * linear(rgb.greenComponent)
                            + 0.0722 * linear(rgb.blueComponent))
                }
            }
            guard !luminance.isEmpty else { return nil }
            luminance.sort()
            let ground = luminance[luminance.count / 2]
            let strokes = luminance.map { (max($0, ground) + 0.05) / (min($0, ground) + 0.05) }
                .filter { $0 > 1.05 }.sorted(by: >)
            guard !strokes.isEmpty else { return nil }
            ratios.append(strokes[dense ? strokes.count / 8 : 0])
        }
        return ratios.min()
    }

    /// Configuration kinds retain zero counts. VoiceOver skips the count for an empty suggestion list and never reads
    /// the visible number column separately.
    @MainActor
    func testSidebarCountsAreSpokenOnlyByTheTitle() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        let sidebar = app.outlines.firstMatch
        // A text search also matches the title's spoken value. Exclude the title and look for other text in the same
        // row that announces the same number.
        func isSpokenAgain(_ number: String, besides title: String) -> Bool {
            let row = sidebar.outlineRows.containing(.staticText, identifier: title).firstMatch
            XCTAssertTrue(row.exists, title)
            let other = NSPredicate(format: "identifier != %@ AND (label == %@ OR value == %@)", title, number, number)
            return row.staticTexts.matching(other).firstMatch.exists
        }
        // The Skills page lists both deploy and the legacy command release-notes.
        for (id, count) in [("kind:skills", "2"), ("kind:messaging", "0")] {
            let title = element(app, id)
            XCTAssertTrue(title.waitForExistence(timeout: patience))
            XCTAssertEqual(title.value as? String, count)
            XCTAssertFalse(title.label.contains(count))
            XCTAssertFalse(isSpokenAgain(count, besides: id))
        }
        element(app, "module:improve").click()
        let suggestions = element(app, "improve:suggestions")
        XCTAssertTrue(suggestions.waitForExistence(timeout: patience))
        XCTAssertEqual(suggestions.value as? String ?? "", "")
        XCTAssertFalse(suggestions.label.contains("0"))
        XCTAssertFalse(isSpokenAgain("0", besides: "improve:suggestions"))
    }

    /// Overview, the detail view, and search.
    @MainActor
    func testOverviewDetailsAndSearch() throws {
        let app = try TestEnvironment.app(for: self)
        app.launch()
        XCTAssertTrue(app.buttons["overview:health:claudeCode"].waitForExistence(timeout: patience))
        try audit(app)
        element(app, "kind:mcp").click()
        let row = app.buttons["row:notes"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: patience))
        row.click()
        XCTAssertTrue(element(app, "detail:verification").waitForExistence(timeout: patience))
        try audit(app)
        app.typeKey("k", modifierFlags: .command)
        let field = app.textFields["search:field"]
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        XCTAssertTrue(field.label == "Search" || field.title == "Search")
        try audit(app)
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(field.waitForNonExistence(timeout: patience))
        let width = app.sliders["panel:edge"].firstMatch
        XCTAssertTrue(width.waitForExistence(timeout: patience))
        XCTAssertTrue(width.label == "Panel width" || width.title == "Panel width")
    }

    /// The tool page, Health, Sharing, Hooks, Source files, the project page, and Settings.
    @MainActor
    func testTheOtherPages() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.link(".agents/skills/deploy", to: ".claude/skills/deploy", for: app)
        app.launch()
        XCTAssertTrue(app.buttons["overview:health:claudeCode"].waitForExistence(timeout: patience))
        app.selectTool("Claude Code")
        for (kind, content) in [
            ("summary", "overview:claudeCode"), ("health", "diagnostic:source"), ("shared", "sharing:"),
            ("settings", "row:model"), ("hooks", "kind:about"),
        ] {
            element(app, "kind:\(kind)").click()
            // Match only the prefix because Sharing IDs end with the file ID.
            let shown = app.descendants(matching: .any)
                .matching(NSPredicate(format: "identifier BEGINSWITH %@", content)).firstMatch
            XCTAssertTrue(shown.waitForExistence(timeout: patience), kind)
            try audit(app)
        }
        element(app, "kind:allFiles").click()
        let file = app.buttons["file:settings.json"].firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: patience))
        file.click()
        XCTAssertTrue(app.showing("\"outputStyle\"").waitForExistence(timeout: patience))
        try audit(app)
        app.selectProject("app")
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        try audit(app)
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        try audit(app, in: app.windows.containing(.button, identifier: "settings:folders").firstMatch)
    }

    /// The session list, timeline, details of one step, and changed files.
    @MainActor
    func testSessions() throws {
        let app = try SessionHome.app(for: self)
        app.launch()
        element(app, "module:improve").click()
        let session = element(app, "session:Add a coupon code to the checkout page")
        XCTAssertTrue(session.waitForExistence(timeout: patience))
        try audit(app)
        session.click()
        let turn = element(app, "turn:0")
        XCTAssertTrue(turn.waitForExistence(timeout: patience))
        turn.click()
        element(app, "step:1").click()
        XCTAssertTrue(app.showing("+ const coupon = 3").waitForExistence(timeout: patience))
        try audit(app)
        element(app, "session:view").radioButtons["Files 1"].click()
        XCTAssertTrue(element(app, "file:pricing.ts").waitForExistence(timeout: patience))
        try audit(app)
    }
    /// Suggestions and Results in collapsed and expanded states and with a diff.
    @MainActor
    func testSuggestionsAndResults() throws {
        let app = try ReviewHome.app(for: self, mode: "normal", language: "en")
        app.launch()
        element(app, "module:improve").click()
        let check = element(app, "session-check:\(ReviewHome.coupon)")
        XCTAssertTrue(check.waitForExistence(timeout: patience))
        check.click()
        try audit(app)
        element(app, "sessions:review").click()
        let accept = element(app, "suggestion:accept")
        XCTAssertTrue(accept.waitForExistence(timeout: patience))
        XCTAssertFalse(check.exists)
        try audit(app)
        element(app, "suggestion:discuss").click()
        XCTAssertTrue(element(app, "suggestion:message").waitForExistence(timeout: patience))
        // Focusing a text field also exposes the system Emoji & Symbols control in the Touch Bar outside the window.
        try audit(app, in: app.mainWindow)
        element(app, "panel:close").click()
        let suggestion = element(app, "suggestion:\(ReviewHome.title)")
        suggestion.click()
        XCTAssertTrue(accept.waitForNonExistence(timeout: patience))
        try audit(app)
        suggestion.click()
        XCTAssertTrue(accept.waitForExistence(timeout: patience))
        accept.click()
        XCTAssertTrue(app.showing("+ \(ReviewHome.change)").waitForExistence(timeout: patience))
        try audit(app)
        element(app, "improve:results").click()
        XCTAssertTrue(element(app, "result:\(ReviewHome.title)").waitForExistence(timeout: patience))
        try audit(app)
    }
}

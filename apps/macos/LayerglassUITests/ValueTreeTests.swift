// Checks that nested values expand fully and stay expanded on return. Secrets in merged values are revealed from their
// respective source files. Each test uses its own `TestEnvironment`.

import XCTest

final class ValueTreeTests: XCTestCase {
    /// The time allowed for scanning and background file reads.
    private let patience: TimeInterval = 20

    /// Finds an element by its stable UI ID.
    @MainActor private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// The container named `name` in the detail value tree. Excludes buttons with the same name in the list and folder
    /// tree.
    @MainActor private func container(_ app: XCUIApplication, _ name: String) -> XCUIElement {
        app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@ AND label CONTAINS %@", "value:", name)
        ).firstMatch
    }

    @MainActor
    func testNestedValuesExpandAndRemainExpandedAfterOpeningTheirSource() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            """
            {
              "pluginConfigs": {
                "demo": {
                  "options": {
                    "modes": [
                      { "name": "deep-value", "password": "fake-nested-password" }
                    ]
                  }
                }
              }
            }
            """, to: ".claude/settings.json", for: app)
        app.launch()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        element(app, "row:pluginConfigs").click()
        for name in ["demo", "options", "modes", "[0]"] {
            let branch = container(app, name)
            XCTAssertTrue(branch.waitForExistence(timeout: patience), name)
            branch.click()
        }
        XCTAssertTrue(app.showing("deep-value").waitForExistence(timeout: patience))
        try app.requireMask("fake-nested-password")

        // Drag the detail column from its normal width to its minimum and back. The grid must resize and keep all four
        // levels expanded.
        let handle = element(app, "panel:edge")
        let original = handle.frame.midX
        let minimum = app.mainWindow.frame.maxX - 340
        XCTAssertGreaterThan(minimum - original, 10)
        for target in [minimum, original] {
            let edge = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            let end = edge.withOffset(CGVector(dx: target - handle.frame.midX, dy: 0))
            edge.click(forDuration: 0.2, thenDragTo: end)
            XCTAssertTrue(isSoon { abs(handle.frame.midX - target) <= 2 })
            let leaf = app.showing("deep-value")
            XCTAssertTrue(isSoon { leaf.isHittable && app.mainWindow.frame.contains(leaf.frame) })
            try app.requireMask("fake-nested-password")
        }
        app.buttons["Show the value"].firstMatch.click()
        XCTAssertTrue(isSoon { app.displaysValue("fake-nested-password") })

        let source = app.links["settings.json, line 6"].firstMatch
        XCTAssertTrue(source.waitForExistence(timeout: patience))
        source.click()
        XCTAssertTrue(element(app, "file:marked").waitForExistence(timeout: patience))
        element(app, "panel:back").click()
        XCTAssertTrue(
            app.showing("deep-value").waitForExistence(timeout: patience),
            "the expanded nested value should still be visible after going back")
        try app.requireMask("fake-nested-password")
    }

    @MainActor
    func testMergedSecretsUseTheFileEachLeafActuallyCameFrom() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            """
            {
              "env": {
                "PERSONAL_TOKEN": "fake-personal-secret"
              }
            }
            """, to: ".claude/settings.json", for: app)
        try TestEnvironment.write(
            """
            {
              "env": {

                "PROJECT_TOKEN": "fake-project-secret"
              }
            }
            """, to: "work/app/.claude/settings.json", for: app)
        app.launch()
        app.selectProject("app")
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:env").waitForExistence(timeout: patience))
        element(app, "row:env").click()
        let effective = element(app, "setting-value:effective")
        let written = element(app, "setting-value:written")
        let personal = leaf("PERSONAL_TOKEN", in: effective)
        let project = leaf("PROJECT_TOKEN", in: effective)
        let original = leaf("PROJECT_TOKEN", in: written)
        for row in [personal, project, original] {
            XCTAssertTrue(row.buttons["Show the value"].waitForExistence(timeout: patience))
        }
        XCTAssertTrue(personal.links["settings.json, line 3"].exists)
        XCTAssertTrue(project.links["settings.json, line 4"].exists)
        XCTAssertTrue(original.links["settings.json, line 4"].exists)
        XCTAssertFalse(leaf("PERSONAL_TOKEN", in: written).exists)
        try app.requireMask("fake-personal-secret")
        try app.requireMask("fake-project-secret")

        personal.buttons["Show the value"].click()
        XCTAssertTrue(isSoon { personal.displaysValue("fake-personal-secret", exact: true) })
        try app.requireMask("fake-project-secret")
        XCTAssertTrue(project.buttons["Show the value"].exists)
        XCTAssertTrue(original.buttons["Show the value"].exists)

        project.buttons["Show the value"].click()
        XCTAssertTrue(isSoon { project.displaysValue("fake-project-secret", exact: true) })
        XCTAssertTrue(original.buttons["Show the value"].exists)
        try original.requireMask("fake-project-secret")

        original.buttons["Show the value"].click()
        XCTAssertTrue(isSoon { original.displaysValue("fake-project-secret", exact: true) })
        original.buttons["Hide the value"].click()
        XCTAssertTrue(original.buttons["Show the value"].waitForExistence(timeout: patience))
        try original.requireMask("fake-project-secret")
        XCTAssertTrue(project.displaysValue("fake-project-secret", exact: true))
    }

    /// Locates a leaf by the key shown in the current value tree. Two source sections can have leaves with the same
    /// name.
    @MainActor private func leaf(_ name: String, in section: XCUIElement) -> XCUIElement {
        section.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "value-entry:"))
            .containing(NSPredicate(format: "label == %@ OR value == %@", name, name)).firstMatch
    }
}

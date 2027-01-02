// Visits Overview, tool pages, details, search, projects, and Settings, saving screenshots by page. Chinese cases check
// translations. Dark mode cases change only temporary preferences.

import XCTest

final class LookTests: XCTestCase {
    /// The time limit for the initial scan and for each page to appear.
    let patience: TimeInterval = 20

    /// Finds a control by ID in the full accessibility tree.
    @MainActor
    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Visits the temporary configuration's pages in order, using the Overview label in the current language and
    /// prefixing screenshot names for this run.
    @MainActor
    private func walk(_ app: XCUIApplication, _ prefix: String, overview: String) {
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        app.outlines.staticTexts[overview].click()
        XCTAssertTrue(element(app, "overview:claudeCode").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(prefix)-overview")
        element(app, "overview:claudeCode").click()
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(prefix)-tool")
        element(app, "kind:settings").click()
        XCTAssertTrue(element(app, "row:model").waitForExistence(timeout: patience))
        element(app, "row:model").click()
        // The screenshot must include the close button after it slides into the window. While the title is visible at
        // the top of the page, it shouldn't also appear beside the breadcrumbs.
        let close = app.buttons[prefix.hasPrefix("zh") ? "关闭 Esc" : "Close (Esc)"]
        var previous = CGRect.null
        XCTAssertTrue(
            isSoon {
                guard close.exists && close.isHittable else { return false }
                let frame = close.frame
                defer { previous = frame }
                return !frame.isEmpty && frame == previous && app.mainWindow.frame.contains(frame)
            })
        XCTAssertFalse(element(app, "panel:title").exists)
        let edge = element(app, "panel:edge")
        let row = element(app, "row:model")
        XCTAssertTrue(isSoon { edge.exists && row.isHittable && row.frame.maxX <= edge.frame.midX })
        keepScreenshot(app, "\(prefix)-panel")
        app.typeKey("k", modifierFlags: .command)
        let field = element(app, "search:field")
        XCTAssertTrue(field.waitForExistence(timeout: patience))
        field.typeText("deplo")
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "deploy")).firstMatch
                .waitForExistence(timeout: patience))
        keepScreenshot(app, "\(prefix)-search")
        field.typeKey(.escape, modifierFlags: [])
        app.selectProject("app")
        XCTAssertTrue(element(app, "kind:settings").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(prefix)-project")
        app.typeKey(",", modifierFlags: .command)
        XCTAssertTrue(element(app, "settings:folders").waitForExistence(timeout: patience))
        keepScreenshot(app, "\(prefix)-settings")
    }

    @MainActor
    func testEveryPageInChinese() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        try TestEnvironment.write(
            #"{"appearance":"light"}"#,
            to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        app.launch()
        XCTAssertTrue(app.outlines.staticTexts["概览"].waitForExistence(timeout: patience))
        walk(app, "zh", overview: "概览")
        // The folder management button expands on demand. Check its accessible name and the actions it reveals to avoid
        // matching identical text elsewhere in the window.
        let folders = app.buttons["settings:folders"].firstMatch
        XCTAssertTrue(try folders.snapshot().first { $0.includes("手动添加的文件夹") } != nil)
        folders.click()
        let add = app.buttons["settings:addFolder"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: patience))
        XCTAssertTrue(try add.snapshot().first { $0.includes("添加文件夹") } != nil)
    }

    @MainActor
    func testEveryPageInDarkAppearance() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            "{ \"appearance\": \"dark\" }\n",
            to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        app.launch()
        walk(app, "dark", overview: "Overview")
        // Identify the main window by its sidebar.
        let main = app.windows.containing(.outline, identifier: nil).firstMatch
        XCTAssertTrue(isSoon { main.brightness < 0.5 }, "the main window is dark")
    }

    @MainActor
    func testEveryPageInEnglishLightAppearance() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(
            #"{"appearance":"light"}"#,
            to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        app.launch()
        walk(app, "en-light", overview: "Overview")
        XCTAssertTrue(isSoon { app.mainWindow.brightness > 0.5 })
    }

    @MainActor
    func testEveryPageInChineseDarkAppearance() throws {
        let app = try TestEnvironment.app(for: self, language: "zh-Hans")
        try TestEnvironment.write(
            #"{"appearance":"dark"}"#,
            to: "Library/Application Support/io.github.astrix74.layerglass/preferences.json", for: app)
        app.launch()
        walk(app, "zh-dark", overview: "概览")
        XCTAssertTrue(isSoon { app.mainWindow.brightness < 0.5 })
    }

    @MainActor
    func testLongSidebarNameAtDefaultAndMinimumWidthInBothLanguages() throws {
        for (language, name) in [("en", "Cross-session messaging"), ("zh-Hans", "跨会话消息传递")] {
            let app = try TestEnvironment.app(for: self, language: language)
            app.launch()
            let outline = app.outlines.firstMatch
            let title = outline.staticTexts[name]
            let category = element(app, "kind:messaging")
            func showsPage(_ name: String) -> Bool {
                app.staticTexts.matching(identifier: name).allElementsBoundByIndex.contains {
                    $0.frame.minX >= outline.frame.maxX
                }
            }
            XCTAssertTrue(category.waitForExistence(timeout: patience))
            XCTAssertEqual(title.label, name)
            keepScreenshot(app, "sidebar-\(language)-default")

            let window = app.mainWindow
            let right = window.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5))
                .withOffset(CGVector(dx: -1, dy: 0))
            right.click(forDuration: 0.2, thenDragTo: right.withOffset(CGVector(dx: 880 - window.frame.width, dy: 0)))
            XCTAssertTrue(isSoon { window.frame.width <= 905 }, "Window width was \(window.frame.width) pt")
            let divider = window.splitters.firstMatch
            if divider.exists {
                let edge = divider.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                edge.click(forDuration: 0.2, thenDragTo: edge.withOffset(CGVector(dx: -100, dy: 0)))
            }
            XCTAssertEqual(title.label, name)
            category.click()
            XCTAssertTrue(isSoon { showsPage(name) })
            app.typeKey(.downArrow, modifierFlags: [])
            XCTAssertTrue(isSoon { showsPage("Hooks") })
            app.typeKey(.upArrow, modifierFlags: [])
            XCTAssertTrue(isSoon { showsPage(name) })
            keepScreenshot(app, "sidebar-\(language)-minimum")
            let settings = app.toolbars.buttons["settings:open"]
            XCTAssertTrue(settings.isHittable)
            XCTAssertTrue(window.frame.contains(settings.frame))
            XCTAssertTrue(app.toolMenu.waitForExistence(timeout: 5))
            app.selectTool("Codex")
            XCTAssertTrue(app.buttons["overview:codex"].waitForExistence(timeout: patience))
            app.selectTool("Claude Code")
            XCTAssertTrue(app.buttons["overview:claudeCode"].waitForExistence(timeout: patience))
            app.terminate()
        }
    }
}

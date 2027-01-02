// Exercises the workspace repeatedly in one process to verify that shared targets, static details, live updates, and
// Health all use the same scope.
import XCTest

final class WorkspaceTests: XCTestCase {
    private enum TestFailure: Error { case missingControl }

    @MainActor
    func testSharedSkillStaticDetailsAndRefreshInOneWindow() async throws {
        continueAfterFailure = false
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.link(".agents/skills/deploy", to: ".claude/skills/deploy", for: app)
        try TestEnvironment.write(
            #"{"mcpServers":{"trial":{"type":"http","url":"https://example.org/mcp","headers":{"Authorization":"Bearer synthetic-value"}}}}"#,
            to: ".claude.json", for: app)
        app.launch()
        // Only the guest test plan enables the stability regression test. Normal checks run the same sequence once. The
        // long test keeps the same window and process throughout.
        let clock = SuspendingClock()
        let longRun = ProcessInfo.processInfo.environment["LAYERGLASS_TART_SOAK"] == "1"
        let deadline = clock.now + .seconds(60 * 60)
        var round = 0
        repeat {
            round += 1
            try exerciseWorkspace(app)
            guard longRun else { break }
            print("Layerglass workspace round", round)
            // The test process marks when each round actually becomes idle. Write only the round number and time to the
            // temporary directory the script created in the guest. The external check verifies the process ID by
            // executable path.
            let path = try XCTUnwrap(ProcessInfo.processInfo.environment["LAYERGLASS_TART_SOAK_MARK"])
            guard path.wholeMatch(of: /\/private\/tmp\/layerglass-check\.[a-zA-Z0-9]+\/samples\.mark/) != nil
            else { throw TestFailure.missingControl }
            let mark = "\(round) \(Int(Date().timeIntervalSince1970))\n"
            try Data(mark.utf8).write(to: URL(fileURLWithPath: path), options: .atomic)
            try await Task.sleep(for: .seconds(35))
            if clock.now >= deadline && round >= 60 { break }
        } while true
    }

    /// Switches tools, searches, opens details, and checks Sharing and the guidance for the original tool in each
    /// round. Then simulates external corruption and recovery in the temporary directory.
    @MainActor
    private func exerciseWorkspace(_ app: XCUIApplication) throws {
        // The long test used to leave `XCTElementFilteringTransformer` in the process under test. Filter a single
        // frame's accessibility tree in the test process.
        func wait(
            _ description: String, stable: Bool = false,
            _ matches: (any XCUIElementSnapshot) -> Bool
        ) throws -> any XCUIElementSnapshot {
            var previous = CGRect.null
            let deadline = Date().addingTimeInterval(15)
            repeat {
                let tree = try app.snapshot()
                if let match = tree.first(matching: matches) {
                    if !stable || match.frame == previous { return match }
                    previous = match.frame
                } else {
                    previous = .null
                }
                Thread.sleep(forTimeInterval: 0.1)
            } while Date() < deadline
            // If the app stalls, we can't verify that the interface is masked. Report only the failed step to avoid
            // attaching the window contents automatically.
            XCTFail("Missing or unstable control: \(description)")
            throw TestFailure.missingControl
        }

        func expectText(_ text: String) throws {
            _ = try wait(text) { $0.includes(text) }
        }

        // Use the current element's accessibility bounds without assuming a window size, child element type, or fixed
        // coordinates.
        func press(_ node: any XCUIElementSnapshot) {
            let frame = node.frame
            let window = app.windows.firstMatch
            let bounds = window.frame
            guard !frame.isEmpty, !bounds.isEmpty, bounds.contains(CGPoint(x: frame.midX, y: frame.midY)) else {
                XCTFail("Control is outside the active window")
                return
            }
            let point = CGVector(dx: (frame.midX - bounds.minX) / bounds.width, dy: (frame.midY - bounds.minY) / bounds.height)
            window.coordinate(withNormalizedOffset: point).click()
        }

        func select(_ id: String) throws {
            // The first snapshot already contains the button while the detail column slides in, but its horizontal
            // position is still changing.
            press(try wait(id, stable: true) { $0.identifier == id && !$0.frame.isEmpty })
        }

        func switchTool(_ name: String, expecting category: String) throws {
            app.selectTool(name)
            _ = try wait(category) { $0.identifier == category }
        }

        try switchTool("Codex", expecting: "kind:codexInstructions")
        try switchTool("Claude Code", expecting: "kind:claudeMd")
        app.typeKey("k", modifierFlags: .command)
        _ = try wait("Search") { $0.identifier == "search:field" }
        app.typeText("deplo")
        _ = try wait("Search result") { $0.elementType == .button && $0.label.contains("deploy") }
        app.typeKey(.return, modifierFlags: [])
        _ = try wait("/deploy") { $0.elementType == .staticText && $0.texts.contains("/deploy") }

        try select("kind:shared")
        try expectText("Expected to apply in multiple tools")
        try expectText(".agents/skills/deploy")
        try expectText(".claude/skills/deploy")
        try select("kind:mcp")
        try select("row:trial")
        try select("detail:verification")
        let guidance = try wait("MCP guidance") { $0.identifier == "detail:guidance" }
        XCTAssertTrue(guidance.includes("/mcp in Claude Code"))
        let detail = try app.snapshot()
        XCTAssertTrue(detail.first { $0.includes("synthetic-value") } == nil)
        XCTAssertNil(detail.first { $0.elementType == .button && $0.texts.contains("Test…") })

        try select("detail:verification")
        _ = try wait("Guidance collapsed") { node in
            node.elementType == .window && node.first { $0.identifier == "detail:verification" } != nil
                && node.first { $0.identifier == "detail:guidance" } == nil
        }
        app.typeKey(.escape, modifierFlags: [])
        try select("kind:summary")
        try TestEnvironment.write("{", to: ".claude/settings.json", for: app)
        let health = try wait("Overview finding") {
            $0.elementType == .button && $0.identifier == "overview:health:claudeCode" && $0.label.hasSuffix("1 finding")
        }
        press(health)
        try expectText("settings.json")
        try select("kind:codeIntelligence")
        try expectText("settings.json")
        let page = try app.snapshot()
        XCTAssertNil(page.first { $0.includes("No Code intelligence in this setup") })
        try select("kind:health")
        try TestEnvironment.write("{}", to: ".claude/settings.json", for: app)
        try expectText("No issues found in checked sources")
    }
}

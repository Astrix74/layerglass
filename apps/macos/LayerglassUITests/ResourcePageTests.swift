// Uses an isolated temporary configuration to verify that users can mask and reveal specific credentials in the window
// and read to the end of a large file directly from a dependency directory.
import XCTest

final class ResourcePageTests: XCTestCase {
    @MainActor private func element(_ app: XCUIApplication, _ identifier: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: identifier).firstMatch
    }

    @MainActor func testCredentialsAreListedMaskedAndReopeningRequiresANewReveal() throws {
        let app = try TestEnvironment.app(for: self)
        try TestEnvironment.write(#"{"arbitrary":"local fixture value"}"#, to: ".claude/.credentials.json", for: app)
        app.launch()
        let all = element(app, "kind:allFiles")
        XCTAssertTrue(all.waitForExistence(timeout: 20))
        all.click()
        let credentials = element(app, "file:.credentials.json")
        XCTAssertTrue(credentials.waitForExistence(timeout: 10))
        credentials.click()
        let reveal = app.buttons["Show this file’s original text"]
        XCTAssertTrue(reveal.waitForExistence(timeout: 10))
        try app.requireMask("local fixture value")
        reveal.click()
        XCTAssertTrue(app.showing("local fixture value").waitForExistence(timeout: 10))
        element(app, "file:settings.json").click()
        XCTAssertTrue(isSoon { (try? app.requireMask("local fixture value")) != nil })
        credentials.click()
        XCTAssertTrue(reveal.waitForExistence(timeout: 10))
        try app.requireMask("local fixture value")
    }

    @MainActor func testMemoryDirectoryOpensWhenItsOnlyFileIsOutsideThePreview() throws {
        let app = try TestEnvironment.app(for: self)
        let home = try TestEnvironment.home(of: app)
        for index in 0..<64 {
            let directory = home.appendingPathComponent(".codex/memories_v2/00-empty/early-\(index)")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        try TestEnvironment.write("Memory outside preview", to: ".codex/memories_v2/zz-note.md", for: app)
        app.launch()
        app.selectTool("Codex")
        for id in ["kind:codexMemories", "row:memories_v2", "tree:zz-note.md"] {
            let row = element(app, id)
            XCTAssertTrue(row.waitForExistence(timeout: 15), id)
            row.click()
        }
        XCTAssertTrue(app.showing("Memory outside preview").waitForExistence(timeout: 10))
    }

    @MainActor func testAHiddenDependencyFileOpensDirectlyAtItsLastSection() throws {
        let app = try TestEnvironment.app(for: self)
        // The initial preview of this skill includes only SKILL.md. The directory entry must still expand to show
        // dependencies omitted from the preview.
        try TestEnvironment.write(
            "---\nname: lightweight\ndescription: fixture\n---\n# Lightweight", to: ".claude/skills/lightweight/SKILL.md", for: app)
        let inside = ".claude/skills/lightweight/node_modules/example/.details"
        let home = try TestEnvironment.home(of: app)
        let directory = home.appendingPathComponent(inside).deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try TestEnvironment.write(String(repeating: "ordinary line\n", count: 350_000) + "Final paragraph available", to: inside, for: app)
        app.launch()
        let skills = element(app, "kind:skills")
        XCTAssertTrue(skills.waitForExistence(timeout: 20))
        skills.click()
        let item = element(app, "row:lightweight")
        XCTAssertTrue(item.waitForExistence(timeout: 10))
        item.click()
        for name in ["node_modules", "example", ".details"] {
            let row = element(app, "tree:\(name)")
            XCTAssertTrue(row.waitForExistence(timeout: 10), name)
            row.click()
        }
        let last = app.buttons["Last section"]
        XCTAssertTrue(last.waitForExistence(timeout: 10))
        last.click()
        XCTAssertTrue(app.showing("Final paragraph available").waitForExistence(timeout: 15))

        // Watching the configuration file triggers a real global refresh. The next read returns the current file's new
        // ending.
        try TestEnvironment.write(String(repeating: "ordinary line\n", count: 350_000) + "Updated final paragraph", to: inside, for: app)
        let manifest = home.appendingPathComponent(".claude/skills/lightweight/SKILL.md")
        let text = try String(contentsOf: manifest, encoding: .utf8)
        try (text + "\nUpdated fixture").write(to: manifest, atomically: true, encoding: .utf8)
        XCTAssertTrue(app.showing("Updated final paragraph").waitForExistence(timeout: 25))
        XCTAssertTrue(last.exists && !last.isEnabled)
    }

    @MainActor func testOpenedFoldersStayOpenWhenTheResourceFolderChanges() throws {
        let app = try TestEnvironment.app(for: self)
        let skill = ".claude/skills/lightweight"
        try TestEnvironment.write(
            "---\nname: lightweight\ndescription: fixture\n---\n# Lightweight", to: "\(skill)/SKILL.md", for: app)
        let home = try TestEnvironment.home(of: app)
        try FileManager.default.createDirectory(
            at: home.appendingPathComponent("\(skill)/node_modules/example"), withIntermediateDirectories: true)
        try TestEnvironment.write("old", to: "\(skill)/node_modules/example/old.txt", for: app)
        app.launch()
        for id in ["kind:skills", "row:lightweight", "tree:node_modules", "tree:example"] {
            let row = element(app, id)
            XCTAssertTrue(row.waitForExistence(timeout: 20), id)
            row.click()
        }
        XCTAssertTrue(element(app, "tree:old.txt").waitForExistence(timeout: 10))
        try TestEnvironment.write("new", to: "\(skill)/added.txt", for: app)
        XCTAssertTrue(element(app, "tree:added.txt").waitForExistence(timeout: 25))
        XCTAssertTrue(element(app, "tree:old.txt").waitForExistence(timeout: 10))
    }

    /// When the file count drops from 13 to 12, folders switch from collapsed to expanded by default. Folders the user
    /// opened stay open. Two folders with identical masked names expand and collapse independently.
    @MainActor func testFoldersKeepTheChosenStateWhenTheDefaultChangesAndMaskedNamesMatch() throws {
        let app = try TestEnvironment.app(for: self)
        let skill = ".claude/skills/lightweight"
        try TestEnvironment.write(
            "---\nname: lightweight\ndescription: fixture\n---\n# Lightweight", to: "\(skill)/SKILL.md", for: app)
        try TestEnvironment.write("example", to: "\(skill)/docs/example.txt", for: app)
        for index in 1...11 { try TestEnvironment.write("plain", to: "\(skill)/plain\(index).txt", for: app) }
        for (letter, file) in [("A", "one.txt"), ("B", "two.txt")] {
            let name = "ghp_" + String(repeating: letter, count: 36)
            try TestEnvironment.write("text", to: "\(skill)/node_modules/\(name)/\(file)", for: app)
        }
        app.launch()
        for id in ["kind:skills", "row:lightweight", "tree:docs", "tree:node_modules"] {
            let row = element(app, id)
            XCTAssertTrue(row.waitForExistence(timeout: 20), id)
            row.click()
        }
        XCTAssertTrue(element(app, "tree:example.txt").waitForExistence(timeout: 10))
        let masked = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tree:•'"))
        XCTAssertTrue(masked.firstMatch.waitForExistence(timeout: 10))
        XCTAssertEqual(masked.count, 2)
        masked.element(boundBy: 0).click()
        XCTAssertTrue(element(app, "tree:one.txt").waitForExistence(timeout: 10))
        XCTAssertFalse(element(app, "tree:two.txt").exists)

        let removed = try TestEnvironment.home(of: app).appendingPathComponent("\(skill)/plain11.txt")
        try FileManager.default.removeItem(at: removed)
        let gone = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: element(app, "tree:plain11.txt"))
        XCTAssertEqual(XCTWaiter.wait(for: [gone], timeout: 25), .completed)
        XCTAssertTrue(element(app, "tree:example.txt").waitForExistence(timeout: 10))
    }
}

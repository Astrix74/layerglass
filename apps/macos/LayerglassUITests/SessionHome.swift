// Writes fictional Claude Code session records in a temporary home folder. The format matches real records, and all the
// content is made up.
import Foundation
import XCTest

/// A session record whose timestamp advances one second for each line added.
struct SessionHome {
    /// A fictional secret in command output. Its unmasked value must never appear anywhere.
    static let secret = "sk-ant-api03-" + String(repeating: "f4K3", count: 12)

    /// The folder where the session runs.
    private let folder: String
    /// The session's start time in hours and minutes.
    private let start: String
    private var lines: [String] = []

    private init(folder: String, start: String = "08:59") { (self.folder, self.start) = (folder, start) }

    /// Sets up a temporary home folder, writes two sessions, and returns the app before launch.
    @MainActor
    static func app(for test: XCTestCase, language: String = "en") throws -> XCUIApplication {
        let app = try TestEnvironment.app(for: test, language: language)
        let home = try TestEnvironment.home(of: app).path
        let records = ".claude/projects/-work-app"
        try TestEnvironment.write(coupon(home + "/work/app").text, to: "\(records)/11111111-aaaa.jsonl", for: app)
        try TestEnvironment.write(count(home + "/work/app").text, to: "\(records)/11111111-aaaa/subagents/agent-a1.jsonl", for: app)
        try TestEnvironment.write(
            #"{"description":"Count the callers"}"#, to: "\(records)/11111111-aaaa/subagents/agent-a1.meta.json", for: app)
        try TestEnvironment.write(note(home + "/notes").text, to: ".claude/projects/-notes/22222222-bbbb.jsonl", for: app)
        try TestEnvironment.write("# Notes\n", to: "notes/README.md", for: app)
        return app
    }

    /// The client sends selected text and annotations to the tool. The second selection has no annotation. The user
    /// adds a request at the end.
    @MainActor
    static func addAnnotations(for app: XCUIApplication) throws {
        var session = SessionHome(folder: try TestEnvironment.home(of: app).path + "/work/app")
        session.say(
            """
            # Response annotations:
            Each item contains text selected from an earlier Codex response.
            <response-annotations>
            [{"id":"demo","text":"Apply to all projects","annotation":"Only for checkout"},{"text":"Leave other rules alone"}]
            </response-annotations>

            ## My request:
            Revise the scope
            """)
        session.answer(["type": "text", "text": #":codex-annotation[index="1" id="demo"] I will limit the change to checkout."#])
        try TestEnvironment.write(session.text, to: ".claude/projects/-work-app/66666666-ffff.jsonl", for: app)
    }

    /// Appends one more message from the tool to the notes session.
    @MainActor
    static func continueNotes(for app: XCUIApplication) throws {
        var session = note(try TestEnvironment.home(of: app).path + "/notes")
        session.say("Sort them by date")
        try append(session, to: ".claude/projects/-notes/22222222-bbbb.jsonl", for: app)
    }

    /// Adds a user message to the main session at the current time.
    @MainActor
    static func sayNow(_ text: String, for app: XCUIApplication) throws {
        var session = SessionHome(folder: try TestEnvironment.home(of: app).path + "/work/app")
        session.add(
            "user",
            [
                "message": ["role": "user", "content": text], "promptSource": "sdk",
                "timestamp": Date.now.ISO8601Format(.init(includingFractionalSeconds: true)),
            ])
        try append(session, to: ".claude/projects/-work-app/11111111-aaaa.jsonl", for: app)
    }

    /// Appends the last line to a session record.
    @MainActor
    private static func append(_ session: SessionHome, to path: String, for app: XCUIApplication) throws {
        let writer = try FileHandle(forWritingTo: TestEnvironment.home(of: app).appendingPathComponent(path))
        try writer.seekToEnd()
        try writer.write(contentsOf: Data(((session.lines.last ?? "") + "\n").utf8))
        try writer.close()
    }

    /// Adds up to 59 single-message sessions, one minute apart going backward from 08:58 UTC. The Tab test assumes
    /// this hour falls on one local date so it only has to pass one date checkbox.
    @MainActor
    static func add(_ count: Int, for app: XCUIApplication) throws {
        let folder = try TestEnvironment.home(of: app).path + "/work/app"
        for number in 0..<count {
            var session = SessionHome(folder: folder, start: String(format: "08:%02d", 58 - number))
            session.say("Question \(number)")
            try TestEnvironment.write(session.text, to: ".claude/projects/-work-app/33333333-\(1000 + number).jsonl", for: app)
        }
    }

    /// Adds a session with dozens of messages, too many to fit on one screen.
    @MainActor
    static func addLongTalk(_ title: String, for app: XCUIApplication) throws {
        var session = SessionHome(folder: try TestEnvironment.home(of: app).path + "/work/app")
        session.say(title)
        session.say("Also cover the empty code")
        for number in 1...50 { session.say("Then look at page \(number)") }
        try TestEnvironment.write(session.text, to: ".claude/projects/-work-app/55555555-eeee.jsonl", for: app)
    }

    /// Adds a session that edits `count` files one at a time.
    @MainActor
    static func addEdits(_ count: Int, for app: XCUIApplication) throws {
        let folder = try TestEnvironment.home(of: app).path + "/work/app"
        var session = SessionHome(folder: folder)
        session.say("Rename the total")
        for number in 1...count {
            let file = "\(folder)/page\(number).ts"
            session.call("edit\(number)", "Edit", ["file_path": file])
            let change: [String: Any] = [
                "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1, "lines": ["-const total = 1", "+const sum = 1"],
            ]
            session.finish("edit\(number)", "ok", detail: ["filePath": file, "structuredPatch": [change]])
        }
        try TestEnvironment.write(session.text, to: ".claude/projects/-work-app/77777777-abcd.jsonl", for: app)
    }

    /// The last line written by `addLongOutput`.
    static let lastLine = "the last line"

    /// Adds a session with command output long enough that only the beginning appears at first.
    @MainActor
    static func addLongOutput(for app: XCUIApplication) throws {
        var session = SessionHome(folder: try TestEnvironment.home(of: app).path + "/work/app")
        session.say("Print every line")
        session.call("print", "Bash", ["command": "seq 3000"])
        session.finish("print", String(repeating: "another line\n", count: 3_000) + lastLine, detail: ["interrupted": false])
        try TestEnvironment.write(session.text, to: ".claude/projects/-work-app/44444444-dddd.jsonl", for: app)
    }

    /// The main session has two user messages, reasoning, an edit and the hook it triggers, a failed command, a
    /// subagent, loaded rules, and usage for each reply.
    private static func coupon(_ folder: String) -> SessionHome {
        var session = SessionHome(folder: folder)
        let file = folder + "/pricing.ts"
        session.attach([
            "type": "instructions", "files": [["path": folder + "/CLAUDE.md", "type": "Project", "content": "An older rule."]],
        ])
        session.say("Add a coupon code to the checkout page")
        session.answer(["type": "thinking", "thinking": "Decide whether tax comes first."])
        session.call("edit", "Edit", ["file_path": file])
        session.finish(
            "edit", "ok",
            detail: [
                "filePath": file,
                "structuredPatch": [
                    [
                        "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 2,
                        "lines": ["-const total = 1", "+const total = 2", "+const coupon = 3"],
                    ]
                ],
            ])
        session.attach([
            "type": "hook_success", "hookName": "PostToolUse:Edit", "hookEvent": "PostToolUse", "toolUseID": "edit",
            "command": "pnpm lint --fix", "stdout": "2 files checked", "exitCode": 0, "durationMs": 640,
        ])
        session.call("test", "Bash", ["command": "pnpm test checkout", "description": "Run the checkout tests"])
        session.finish("test", "Exit code 1\nFAIL checkout\nANTHROPIC_API_KEY=\(secret)", failed: true, detail: "Error: Exit code 1")
        session.call("count", "Agent", ["description": "Count the callers", "prompt": "Count them"])
        session.finish("count", "Three callers", detail: ["agentId": "a1", "status": "completed"])
        session.answer(["type": "text", "text": "The coupon is applied **before** tax."])
        session.say("Also cover the empty code")
        session.answer(["type": "text", "text": "Covered."])
        return session
    }

    /// The subagent started by the session above.
    private static func count(_ folder: String) -> SessionHome {
        var session = SessionHome(folder: folder)
        session.say("Count the callers of total()", inside: true)
        session.answer(["type": "text", "text": "There are three."])
        return session
    }

    /// A session in another folder that appears only when viewing This Mac.
    private static func note(_ folder: String) -> SessionHome {
        var session = SessionHome(folder: folder)
        session.say("Tidy the notes")
        session.answer(["type": "text", "text": "Done."])
        return session
    }

    private var text: String { lines.joined(separator: "\n") + "\n" }

    private mutating func say(_ text: String, inside: Bool = false) {
        add("user", ["message": ["role": "user", "content": text], "promptSource": "sdk", "isSidechain": inside])
    }

    private mutating func answer(_ block: [String: Any]) {
        add(
            "assistant",
            [
                "message": [
                    "id": "reply-\(lines.count)", "role": "assistant", "model": "claude-opus", "content": [block],
                    "usage": ["input_tokens": 1_200, "cache_read_input_tokens": 45_000, "output_tokens": 320],
                ]
            ])
    }

    private mutating func call(_ id: String, _ name: String, _ input: [String: Any]) {
        answer(["type": "tool_use", "id": id, "name": name, "input": input])
    }

    private mutating func finish(_ id: String, _ text: String, failed: Bool = false, detail: Any) {
        add(
            "user",
            [
                "message": ["role": "user", "content": [["type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed]]],
                "toolUseResult": detail,
            ])
    }

    private mutating func attach(_ attachment: [String: Any]) { add("attachment", ["attachment": attachment]) }

    /// Adds the fields the tool writes on every line.
    private mutating func add(_ kind: String, _ fields: [String: Any]) {
        let second = lines.count < 10 ? "0\(lines.count)" : "\(lines.count)"
        var row: [String: Any] = [
            "type": kind, "timestamp": "2026-12-01T\(start):\(second).000Z", "cwd": folder, "version": "2.1.358",
            "gitBranch": "coupon", "isSidechain": false, "parentUuid": NSNull(),
        ]
        row.merge(fields) { $1 }
        let data = try? JSONSerialization.data(withJSONObject: row, options: [.sortedKeys, .withoutEscapingSlashes])
        lines.append(data.map { String(decoding: $0, as: UTF8.self) } ?? "")
    }
}

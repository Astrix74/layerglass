// Hook rows prefer the name of the file the command actually references. If all references fail, the row keeps a
// missing file's name. If there are no file references, it shows "Command".

import Testing

@testable import Layerglass

struct HookLeadTests {
    /// Builds a table of names keyed by file ID from the report.
    private let names = ["f1": "notify.sh", "f2": "guard.py", "f3": "claude-hook.sh"]

    /// Creates a command's file reference as recognized by the core.
    private func named(_ text: String, _ state: UseState, file: String? = nil, how: UseHow = .run) -> Use {
        Use(how: how, text: text, state: state, item: nil, file: file, problem: nil, written: nil)
    }

    /// Uses the references to determine what appears first in the row.
    private func lead(_ uses: [Use]) -> KindSections.HookLead {
        KindSections.hookLead(uses) { names[$0] }
    }

    @Test func aFileOnThisMacLeadsWithItsName() {
        #expect(lead([named("~/.claude/hooks/notify.sh", .found, file: "f1")]) == .file("notify.sh"))
    }

    @Test func aFileThatIsntThereLeadsWithTheNameWrittenAndIsMarkedMissing() {
        #expect(lead([named("~/.claude/hooks/gone.py", .missing)]) == .missing("gone.py"))
        // A name without a directory prefix is already the last path component.
        #expect(lead([named("gone.py", .missing)]) == .missing("gone.py"))
    }

    @Test func aFileThatIsThereLeadsEvenWhenAnotherTheCommandNamesIsnt() {
        // A cross-platform command references both a local shell script that exists and a missing Windows script.
        let windows = named("~/.orca/agent-hooks/claude-hook.cmd", .missing)
        let shell = named("~/.orca/agent-hooks/claude-hook.sh", .found, file: "f3")
        #expect(lead([windows, shell]) == .file("claude-hook.sh"))
        #expect(lead([shell, windows]) == .file("claude-hook.sh"))
        // A directory mentioned in the command arguments doesn't count as an executable file.
        #expect(lead([named("~/work", .folder), shell]) == .file("claude-hook.sh"))
        // When all candidate files are missing, highlight the first missing file in the declaration.
        #expect(lead([windows, named("~/other.sh", .missing)]) == .missing("claude-hook.cmd"))
    }

    @Test func aCommandThatNamesNoFileIsJustACommand() {
        #expect(lead([]) == .command)
        // References used for other purposes, such as ordinary links, don't count as command files.
        #expect(lead([named("docs/a.md", .missing, how: .link)]) == .command)
    }
}

// Checks the outcomes shown in timeline rows and the facts in the detail column.
import Foundation
import Testing

@testable import Layerglass

struct StepFactsTests {
    private func step(_ kind: StepKind, _ status: StepStatus = .done, exitCode: Int32? = nil) -> SessionStep {
        SessionStep(
            number: 0, turn: 0, kind: kind, tool: "", title: "", time: nil, duration: nil, status: status, exitCode: exitCode,
            added: nil, removed: nil, files: 0, hasContent: true, subagent: nil, revision: 0)
    }

    private func preview(_ line: String = "", lines: UInt32 = 0, _ facts: [StepFact] = []) -> StepPreview {
        StepPreview(step: 0, line: line, lines: lines, facts: facts)
    }

    @Test func thePanelTitleAvoidsRepeatingTheCommandOrProse() {
        for kind in [StepKind.command, .thinking, .reply, .read] {
            var item = step(kind)
            item.title = "example.txt"
            #expect(item.panelTitle == (kind == .read ? "example.txt" : kind.label))
        }
    }

    @Test func aCommandShowsTheLineThatTellsTheResult() {
        let command = step(.command)
        #expect(command.result(preview("3 passed", lines: 1)) == "3 passed")
        #expect(command.result(preview("3 passed", lines: 38)) == "3 passed · \(String(localized: "\(UInt32(38)) lines"))")
        #expect(command.result(preview()) == String(localized: "No output"))
        #expect(command.result(preview("...", lines: 1)) == "...")
        #expect(step(.command, .unfinished).result(preview()).isEmpty)
        let hidden = preview("3 passed", lines: 1, [.purpose(text: "Run the tests"), .folder(path: "~/shop"), .timeLimit(ms: 60_000)])
        #expect(command.result(hidden) == "3 passed")
        let stopped = preview("Compiling", lines: 1, [.timedOut])
        #expect(step(.command, .failed).result(stopped) == "\(String(localized: "Timed out")) · Compiling")
    }

    @Test func readingAFileShowsWhichLinesWereReadInsteadOfItsFirstLine() {
        let read = step(.read)
        let range = preview("import Foundation", lines: 200, [.lines(first: 11, count: 200, total: 1_340)])
        let total = UInt32(1_340).formatted()
        #expect(read.result(range) == String(localized: "Lines \("11")–\("210") of \(total)"))
        #expect(read.result(preview("import Foundation", lines: 12)) == String(localized: "\(UInt32(12)) lines"))
        #expect(read.result(preview("", [.lines(first: 1, count: 0, total: 0)])) == String(localized: "Empty"))
        #expect(step(.read, .failed).result(preview("File not found", lines: 1)) == "File not found")
    }

    @Test func aSearchShowsHowManyMatchesItFound() {
        let search = step(.search)
        let found = preview("a.txt:1", lines: 9, [.found(matches: 9, files: 2), .truncated])
        let count = "\(String(localized: "\(UInt32(9)) matches")) · \(String(localized: "\(2) files"))"
        #expect(search.result(found) == "\(count) · \(String(localized: "Only the first results")) · a.txt:1")
        #expect(search.result(preview("", [.found(matches: 0, files: nil)])) == String(localized: "No matches"))
    }

    @Test func aFailedCommandIsLabelledWithItsExitCode() {
        #expect(step(.command, .failed, exitCode: 1).outcomeLabel == String(localized: "Exit code \(Int32(1))"))
        #expect(step(.command, .failed).outcomeLabel == String(localized: "Failed"))
        #expect(step(.command, .done, exitCode: 0).outcomeLabel == nil)
    }

    @Test func shortDurationsKeepTheirPrecision() {
        #expect(durationText(320) == Duration.milliseconds(320).formatted(.units(allowed: [.milliseconds], width: .narrow)))
        #expect(durationText(2_340).contains(2.3.formatted()))
        #expect(!durationText(12_340).contains("."))
        #expect(!durationText(.max).isEmpty)
        #expect(durationText(1_020) == Duration.seconds(1).formatted(.units(allowed: [.seconds], width: .narrow)))
    }

    @Test func usageThatIsNotTiedToAModelIsWhatRemains() {
        let all = TokenUse(input: 10, cached: 6, output: 12, thinking: 2)
        let known = TokenUse(input: 10, cached: 6, output: 6, thinking: nil) + TokenUse(input: 0, cached: 0, output: 5, thinking: 2)
        #expect(known == TokenUse(input: 10, cached: 6, output: 11, thinking: 2))
        #expect(all.remaining(after: known) == TokenUse(input: 0, cached: 0, output: 1, thinking: 0))
        #expect(all.remaining(after: all) == nil)
        #expect(TokenUse(input: .max, cached: 0, output: 1, thinking: nil).total == .max)
    }
}

import Foundation
import Testing

@testable import Layerglass

@MainActor
struct ResultTests {
    private let failed = SuggestionStatus.failed(reason: .other, detail: "partial", files: [], filesKnown: true)
    private let changed = SuggestionStatus.changed(note: "Done", files: ["CLAUDE.md"], filesKnown: true)

    private func file(_ undo: UndoState) -> ChangedFile {
        ChangedFile(path: "CLAUDE.md", diff: "+Use tests", added: 1, removed: 0, undo: undo, before: .existing, ours: true)
    }

    @Test func countsLeaveOutPendingAndRunningSuggestions() {
        let statuses: [SuggestionStatus] = [.open, .changing(step: nil), .rejected, changed, failed]
        let state = ReviewSample.state(statuses.enumerated().map { ReviewSample.suggestion($0.element, id: String($0.offset)) })
        #expect(state.results(nil).map(\.status) == Array(statuses.dropFirst()))
        #expect(state.results(.changed).map(\.id) == ["3"])
        #expect(state.results(.failed).map(\.id) == ["4"])
        #expect(state.results(.rejected).map(\.id) == ["2"])
        #expect(
            statuses.map(\.label) == [
                String(localized: "Pending"), String(localized: "Making changes"), String(localized: "Rejected"),
                String(localized: "Changed"), String(localized: "Couldn’t change"),
            ])
    }

    @Test func aChangeTheUserStoppedIsNotShownAsAnError() {
        let stopped = SuggestionStatus.failed(reason: .cancelled, detail: "", files: [], filesKnown: true)
        #expect(stopped.stopped && stopped.label == String(localized: "Stopped"))
        #expect(stopped.resultKind == .failed && !failed.stopped)
    }

    @Test func aNewerRejectionDoesNotPushAnOngoingChangeDown() {
        let state = ReviewSample.state([
            ReviewSample.suggestion(.rejected, id: "first"),
            ReviewSample.suggestion(.changing(step: RunStep(kind: .edit, title: "a.txt")), id: "running"),
            ReviewSample.suggestion(failed, id: "last"),
        ])
        #expect(state.results(nil).map(\.id) == ["running", "first", "last"])
    }

    @Test func onlyEmptyFailuresAndRejectionsCanReturnWithoutUndo() {
        #expect(ResultAction.available(.open, files: []) == nil)
        #expect(ResultAction.available(.changing(step: RunStep(kind: .edit, title: "a.txt")), files: nil) == nil)
        #expect(ResultAction.available(changed, files: [file(.ready)]) == .undo)
        #expect(ResultAction.available(changed, files: []) == .undo)
        #expect(ResultAction.available(.rejected, files: nil) == .reopen)
        #expect(ResultAction.available(failed, files: nil) == nil)
        #expect(ResultAction.available(failed, files: []) == .reopen)
        #expect(ResultAction.available(failed, files: [file(.ready)]) == .undo)
        #expect(ResultAction.available(failed, files: [file(.noBackup)]) == nil)
        #expect(ResultAction.available(failed, files: [file(.noBackup), file(.conflict(diff: "+new"))]) == .undo)
    }

    @Test func aFailureTellsThisAttemptFromEarlierOnes() {
        var unsure = file(.conflict(diff: "+new"))
        unsure.ours = false
        #expect(LeftBehind(changed: [], known: true, files: []) == .nothing)
        #expect(LeftBehind(changed: ["CLAUDE.md"], known: true, files: [unsure]) == .thisTime)
        #expect(LeftBehind(changed: [], known: true, files: [file(.ready)]) == .earlier)
        var other = file(.ready)
        other.path = "AGENTS.md"
        #expect(LeftBehind(changed: ["CLAUDE.md"], known: true, files: [other, file(.ready)]) == .both)
        #expect(LeftBehind(changed: [], known: true, files: [file(.ready), unsure]) == nil)
        #expect(LeftBehind(changed: [], known: true, files: [file(.noBackup)]) == nil)
        #expect(LeftBehind(changed: [], known: false, files: [file(.ready)]) == nil)
    }

    @Test func undoShowsEveryConflictIncludingPathsAbsentFromTheFirstRead() {
        var original = file(.ready)
        original.path = "A"
        var first = file(.conflict(diff: "+changed A"))
        first.path = "A"
        first.diff = "+changed A"
        var second = file(.conflict(diff: "+changed B"))
        second.path = "B"
        second.diff = "+changed B"
        guard case .blocked(let both) = Undone(.conflicts(conflicts: UndoConflicts(files: [second, first], seen: "1", safe: 0))),
            case .blocked(let one) = Undone(.conflicts(conflicts: UndoConflicts(files: [second], seen: "2", safe: 1)))
        else { return #expect(Bool(false)) }
        let rows = ResultFile.merge([ResultFile(original)], conflicts: both.files)
        #expect(rows.map(\.id) == ["A", "B"])
        #expect(rows.map(\.file) == [first, second])
        #expect(rows.map(\.blocked) == [true, true] && !both.safe)
        let updated = ResultFile.merge([ResultFile(original)], conflicts: one.files)
        #expect(updated.map(\.file) == [original, second])
        #expect(updated.map(\.blocked) == [false, true] && one.safe)
    }

    @Test func eachUndoStateExplainsWhatCanBeRecovered() {
        #expect(UndoState.ready.explanation == nil)
        #expect(UndoState.unavailable(detail: "denied").explanation?.contains("denied") == true)
        #expect(UndoState.alreadyBack.explanation == String(localized: "This file already matches the original."))
        #expect(
            UndoState.noBackup.explanation
                == String(localized: "This file wasn’t backed up before it changed, so Layerglass can’t show or undo the change."))
        #expect(
            UndoState.conflict(diff: "+edited").explanation
                == String(localized: "This file may have been edited again, so this change can’t be undone on its own."))
    }

    @Test func longDiffStartsWithFourHundredCompleteLines() {
        let page = String(repeating: "+new\n", count: 400)
        #expect(ReadyDiff.preview(page) == page)
        #expect(ReadyDiff.preview(page + "-old") == page)
        #expect(ReadyDiff.preview("+new") == "+new")
        #expect(!ReadyDiff(page).shortened && ReadyDiff(page + "-old").shortened)
        #expect(!ReadyDiff(page + "-old", whole: true).shortened)
    }

    @Test func aVeryLongLineIsCutInsteadOfHidingEverything() {
        let line = "@@ -1 +1 @@\n+" + String(repeating: "字", count: 100_000) + "\n"
        let ready = ReadyDiff(line)
        #expect(ready.shortened)
        let shown = ready.blocks.map { if case .added(let text) = $0 { text } else { "" } }.joined()
        #expect(shown.hasPrefix("+ 字") && shown.hasSuffix("字") && shown.utf8.count > 60_000)
    }
}

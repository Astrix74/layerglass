import Foundation
import Testing

@testable import Layerglass

enum ReviewSample {
    static let place = ReviewPlace(tool: .claudeCode, setup: "work", project: nil)
    static let session = ReviewedSession(id: "one", title: "Checkout", project: nil)
    static let other = ReviewedSession(id: "two", title: "Shipping", project: nil)

    static func run(_ state: RunState) -> ReviewRun {
        ReviewRun(id: "run", place: place, started: 0, sessions: [session, other], automatic: false, window: nil, state: state)
    }

    static func suggestion(_ status: SuggestionStatus, id: String = "rule", updated: Int64 = 10) -> Suggestion {
        Suggestion(
            id: id, tool: .claudeCode, setup: "work", title: "Remember the tax", cause: .notLoaded,
            why: "Only applies to Go", unverified: nil, recommended: .project, reach: .project, rejectedReach: nil,
            project: ReviewProject(id: "shop", name: "Shop"),
            projectFiles: [PlannedFile(path: "CLAUDE.md", change: "Include tax")],
            globalFiles: [PlannedFile(path: "~/.claude/CLAUDE.md", change: "Check pricing")],
            quotes: [
                Quote(session: session, turn: 1, time: 10, text: "Tax"),
                Quote(session: session, turn: 0, time: 5, text: "VAT"),
                Quote(session: other, turn: 0, time: 1, text: "Include postage"),
            ],
            changedBefore: nil, status: status, turns: [], drafts: [], revision: 0, updated: updated)
    }

    static func state(
        _ items: [Suggestion] = [], runs: [ReviewRun] = [], reviewing: Bool = false, latest: LatestReview? = nil,
        followUps: [FollowUp] = []
    ) -> ReviewState {
        ReviewState(
            reviewing: reviewing, runs: runs, latest: latest, suggestions: items, followUps: followUps, schedule: nil, covered: nil,
            reviewed: [],
            elsewhere: [])
    }
}

struct ReviewStateTests {
    @Test func aDecisionInAnotherWindowClearsTheOldError() {
        let initial = ReviewSample.state([ReviewSample.suggestion(.open)])
        let rejected = ReviewSample.state([ReviewSample.suggestion(.rejected)])
        let action = ReviewAction.suggestion("rule")
        #expect(action.applies(from: initial, to: initial))
        #expect(!action.applies(from: initial, to: rejected))
        #expect(!action.applies(from: initial, to: ReviewSample.state()))
        var renamed = ReviewSample.suggestion(.open)
        renamed.title = "New wording"
        #expect(action.applies(from: initial, to: ReviewSample.state([renamed])))
        #expect(!action.applies(from: initial, to: ReviewSample.state([ReviewSample.suggestion(.open, updated: 11)])))
        let failed = ReviewSample.run(.failed(reason: .notFound, detail: ""))
        #expect(!ReviewAction.run(failed.id).applies(from: ReviewSample.state(runs: [failed]), to: initial))
    }

    @Test func aFinishedReviewMarksNewAndRepeatedSuggestions() {
        let old = ReviewSample.state([ReviewSample.suggestion(.open), ReviewSample.suggestion(.open, id: "other")])
        let items = [
            ReviewSample.suggestion(.open, updated: 11), ReviewSample.suggestion(.open, id: "other", updated: 11),
            ReviewSample.suggestion(.open, id: "also", updated: 11),
        ]
        let next = ReviewSample.state(items, latest: LatestReview(id: "run", added: ["also"], updated: ["rule"]))
        #expect(next.found(since: old) == ["rule": .again, "also": .new])
        #expect(next.found(since: next) == nil && next.found(since: nil) == nil)
        #expect(ReviewSample.state(items).found(since: old) == nil)
        // When notifications from two reviews arrive together, the last review determines how to mark the suggestions.
        #expect(next.found(since: ReviewSample.state()) == ["rule": .again, "also": .new])
    }

    @Test func marksOnlyShowWhenTheyTellSuggestionsApart() {
        let pending = [ReviewSample.suggestion(.open), ReviewSample.suggestion(.open, id: "also")]
        #expect(SuggestionMark.shown(["rule": .new, "also": .new], of: "also", among: pending) == nil)
        #expect(SuggestionMark.shown(["also": .new], of: "also", among: pending) == .new)
        #expect(SuggestionMark.shown(["rule": .again, "also": .new], of: "rule", among: pending) == .again)
    }

    @Test func aSuggestionHandledBeforeTheWindowCaughtUpKeepsItsMarkForLater() {
        let old = ReviewSample.state([ReviewSample.suggestion(.open)])
        let next = ReviewSample.state([ReviewSample.suggestion(.rejected)], latest: LatestReview(id: "run", added: [], updated: ["rule"]))
        #expect(next.found(since: old) == ["rule": .again])
    }

    @Test func aReviewThatFindsNothingClearsTheMarks() {
        let old = ReviewSample.state([ReviewSample.suggestion(.open)], latest: LatestReview(id: "one", added: [], updated: ["rule"]))
        let next = ReviewSample.state([ReviewSample.suggestion(.open)], latest: LatestReview(id: "two", added: [], updated: []))
        #expect(next.found(since: old) == [:])
    }

    @Test func aChangeIsJudgedOnlyAfterNewerSessionsWereReviewed() {
        func found(_ id: String, sessions: UInt32, quotes: [Quote] = []) -> FollowUp {
            FollowUp(suggestion: id, sessions: sessions, quotes: quotes, again: nil)
        }
        let quote = ReviewSample.suggestion(.open).quotes[0]
        #expect(found("a", sessions: 0).effect == nil && found("a", sessions: 2).effect == .gone)
        #expect(found("a", sessions: 2, quotes: [quote]).effect == .again)
        #expect(ReviewSample.state().effects == nil)
        let state = ReviewSample.state(followUps: [
            found("a", sessions: 0), found("b", sessions: 1), found("c", sessions: 3), found("d", sessions: 1, quotes: [quote]),
        ])
        #expect(state.followUp(of: "c")?.sessions == 3 && state.followUp(of: "e") == nil)
        let waiting = String(localized: "Too early to tell")
        let effects = "\(ChangeEffect.gone.label) 2 · \(ChangeEffect.again.label) 1 · \(waiting) 1"
        #expect(state.effects == String(localized: "Since these changes: \(effects)"))
    }

    @Test func aSessionOnlyCountsEachSuggestionOnce() {
        let item = ReviewSample.suggestion(.open)
        let state = ReviewSample.state([item, ReviewSample.suggestion(.open, id: "also"), ReviewSample.suggestion(.rejected, id: "no")])
        #expect(item.sessions.map(\.id) == ["one", "two"])
        #expect(state.countsBySession == ["one": 2, "two": 2])
    }

    @Test func eachReachHasItsOwnFilesAndASingleReachDoesNotOfferAChoice() {
        var item = ReviewSample.suggestion(.open)
        #expect(item.scopes(in: [], drafting: true).map(\.scope) == [.project(id: "shop"), .global])
        #expect(item.files(for: item.recommended)[0].path == "CLAUDE.md")
        #expect(item.files(for: .global)[0].change == "Check pricing")
        item.globalFiles = []
        #expect(item.scopes(in: [], drafting: true).map(\.scope) == [.project(id: "shop")])
        item = ReviewSample.suggestion(.open)
        item.projectFiles = []
        #expect(item.scopes(in: [], drafting: true).map(\.scope) == [.global])
    }

    @Test func projectsWithTheSameNameAreToldApartByFolder() {
        let item = ReviewSample.suggestion(.open)
        let projects = ["shop", "other"].map { id in
            ProjectRow(preview: false, id: id, name: "Shop", path: "~/\(id)/Shop", lastUsed: nil, tools: [])
        }
        #expect(item.destination(.project, in: projects) == "Shop — ~/shop")
        #expect(item.destination(.project, in: []) == "Shop")
    }

    @Test func mergingAwayTheSelectedPlanFallsBackToFilesThatStillExist() {
        var item = ReviewSample.suggestion(.open)
        #expect(item.availableReach(.global) == .global)
        item.globalFiles = []
        #expect(item.availableReach(.global) == .project)
        item = ReviewSample.suggestion(.open)
        item.projectFiles = []
        #expect(item.availableReach(.project) == .global)
        #expect(item.availableReach(nil) == .global)
    }

    @Test func runMessagesKeepProgressAndHideCancellation() {
        let step = RunStep(kind: .read, title: "~/notes")
        let run = ReviewSample.run(.running(step: step))
        let name = ToolId.claudeCode.name
        #expect(ReviewSample.state(runs: [run], reviewing: true).reviewing)
        #expect(step.text == "\(StepKind.read.label) ~/notes")
        #expect(RunMessage(run) == .progress(String(localized: "\(name) is reviewing \(2) sessions"), step.text))
        #expect(
            RunMessage(ReviewSample.run(.nothingFound)) == .nothing(String(localized: "Nothing needs changing in these \(2) sessions.")))
        let stopped = ReviewSample.run(.failed(reason: .cancelled, detail: ""))
        #expect(RunMessage(stopped) == nil && !ReviewSample.state(runs: [stopped]).reviewing)
        let failed = ReviewSample.run(.failed(reason: .signedOut, detail: ""))
        let reason = ReviewFailure(reason: .signedOut, detail: "", tool: .claudeCode, changing: false)
        #expect(RunMessage(failed) == .failure(String(localized: "The review of \(2) sessions didn’t finish"), reason))
    }

    @Test func failuresExplainWhatHappenedAndPreserveUsefulDetails() {
        func problem(_ reason: FailureReason, _ detail: String = "", changing: Bool = false) -> ReviewFailure {
            ReviewFailure(reason: reason, detail: detail, tool: .claudeCode, changing: changing)
        }
        let name = ToolId.claudeCode.name
        #expect(problem(.signedOut).message.contains("claude"))
        #expect(problem(.limitReached, "10:30").message.hasSuffix("10:30"))
        #expect(problem(.notFound).message == String(localized: "Couldn’t find the command-line program for \(name)."))
        #expect(problem(.timedOut).message.contains("30"))
        #expect(problem(.timedOut, changing: true).message.contains("15"))
        #expect(problem(.unreadable).message == String(localized: "\(name) didn’t reply in the required format."))
        #expect(problem(.nothingToChange, "Already fixed.").message == "Already fixed.")
        #expect(problem(.nothingToChange).message == String(localized: "\(name) didn’t change any files."))
        #expect(problem(.cancelled, changing: true).message == String(localized: "You stopped this change."))
        #expect(
            problem(.interrupted).message
                == String(localized: "This task was still running when Layerglass quit or Improve was turned off."))
        #expect(problem(.other, "last error").message == String(localized: "\(name) reported an error:"))
        #expect(problem(.other, "last error").diagnostic == "last error")
        #expect(problem(.other).message == String(localized: "\(name) didn’t finish."))
        #expect(problem(.other).diagnostic == nil)
    }

    @Test func aSessionCountsAsReviewedOnlyWhenEverythingInItWasRead() {
        func session(_ started: Int64?, _ last: Int64?) -> SessionSummary {
            SessionSummary(
                id: "one", title: "", folder: "", started: started, lastActive: last, size: 0, version: nil, model: nil, branch: nil,
                subagents: 0, counts: nil)
        }
        let whole = ReviewedSpan(session: "one", through: 10)
        #expect(whole.covers(session(1, 10)) && whole.covers(session(nil, 10)))
        #expect(!whole.covers(session(1, 11)) && !whole.covers(session(1, nil)))
        let part = ReviewedSpan(session: "one", through: nil)
        #expect(!part.covers(session(5, 10)) && !part.covers(session(nil, 10)))
    }

    @Test func onlySuggestionsHandledHereKeepTheirPlace() {
        let handled = ReviewSample.suggestion(.rejected, id: "b")
        let elsewhere = ReviewSample.suggestion(.rejected, id: "d")
        let waiting = ["a", "c", "new"].map { ReviewSample.suggestion(.open, id: $0) }
        var look = ImproveLook()
        look.list(["a", "b", "c", "d"])
        #expect(look.arrange([waiting[2], waiting[0], waiting[1]], from: []) == [waiting[2], waiting[0], waiting[1]])
        look.handle("b")
        let all = waiting + [handled, elsewhere]
        let rows = look.arrange([waiting[2], waiting[0], waiting[1]], from: all)
        #expect(rows.map(\.id) == ["new", "a", "b", "c"])
        look.list(rows.map(\.id))
        #expect(look.arrange([waiting[2], waiting[0], waiting[1]], from: all) == rows)
        #expect(look.arrange([waiting[1]], from: all).map(\.id) == ["b", "c"])
        look.show(.rejected)
        #expect(look.arrange([elsewhere, handled], from: all) == [elsewhere, handled])
    }

    @Test func aSuggestionHandledAfterFilteringTheSameRowsStaysInPlace() {
        let rejected = ReviewSample.suggestion(.rejected, id: "b")
        var look = ImproveLook()
        look.list(["b"])
        look.show(.rejected)
        #expect(look.arrange([rejected], from: [rejected]) == [rejected])
        look.handle("b")
        let returned = ReviewSample.suggestion(.open, id: "b")
        #expect(look.arrange([], from: [returned]) == [returned])
    }

    @Test func aSingleSuggestionIsIntroducedOnlyOnce() {
        var look = ImproveLook()
        #expect(look.introduce(["a", "b"]) == nil)
        #expect(look.introduce(["a"]) == "a")
        #expect(look.introduce(["a"]) == nil)
        #expect(look.introduce(["b"]) == "b")
        #expect(look.introduce(["a"]) == nil)
    }

    @Test func aRunNamesItsSessionsOrTheTimeItCovers() {
        var run = ReviewSample.run(.failed(reason: .offline, detail: ""))
        #expect(run.batch.contains("Checkout"))
        run.sessions = []
        run.automatic = true
        run.window = ReviewWindow(after: 0, through: 86_400_000)
        #expect(
            RunMessage(run)
                == .failure(
                    String(localized: "The automatic review didn’t finish"),
                    ReviewFailure(reason: .offline, detail: "", tool: .claudeCode, changing: false)))
        run.sessions = [ReviewSample.session]
        #expect(RunMessage(run).map { "\($0)" }?.contains(String(localized: "The automatic review didn’t finish")) == true)
        run.sessions = []
        let range = Date(milliseconds: 0)..<Date(milliseconds: 86_400_000)
        #expect(run.batch == range.formatted(.interval.month().day().hour().minute()))
    }

    @Test func aQuoteLeavesOutTheTitleOnlyWhenTheyAreTheSameWords() {
        func quote(_ title: String, _ text: String) -> Quote {
            Quote(session: ReviewedSession(id: "s", title: title, project: nil), turn: 0, time: nil, text: text)
        }
        #expect(quote("Fix `coupon`", "Fix `coupon`\n\nIt fails twice").repeatsTitle)
        #expect(quote("Fix the coupon that…", "Fix the coupon that fails\ntwice").repeatsTitle)
        #expect(!quote("Deploy", "Deploy after the tests pass").repeatsTitle)
    }

    @Test func signInHelpUsesTheMethodRegisteredByTheTool() {
        for (tool, command) in [
            (ToolId.claudeCode, "claude auth login"), (.codex, "codex login"), (ToolId(code: 3), "opencode auth login"),
        ] {
            let problem = ReviewFailure(reason: .signedOut, detail: "", tool: tool, changing: false)
            #expect(problem.message.contains(command))
        }
        let app = "Example"
        #expect(ReviewFailure.signIn(app, method: .openApp) == String(localized: "Open \(app) and sign in, then try again."))
        #expect(ReviewFailure.signIn(app, method: nil) == String(localized: "Sign in to \(app), then try again."))
    }

    @Test func openingAndUndoErrorsIdentifyTheDatabaseOrTheAffectedFile() {
        let name = ToolId.claudeCode.name
        #expect(
            reviewError(ImproveError.Busy, tool: .claudeCode)
                == String(localized: "Wait for \(name) to finish reviewing or making changes."))
        #expect(reviewError(ImproveError.DatabaseDamaged) == String(localized: "The review database is damaged."))
        #expect(reviewError(ImproveError.DatabaseTooNew(version: 8)).contains("8"))
        #expect(reviewError(ImproveError.DatabaseLock(detail: "busy")).contains("busy"))
        #expect(
            reviewError(ImproveError.UndoFirst) == String(localized: "The last change didn’t finish. Deal with what it left behind first."))
        #expect(reviewError(ImproveError.FileChanged(path: "rules.md")).contains("rules.md"))
        let undo = reviewError(ImproveError.CannotUndo(path: "rules.md", detail: "denied"))
        #expect(undo.contains("rules.md") && undo.contains("denied"))
        #expect(reviewError(ImproveError.InvalidSchedule) == String(localized: "Choose a valid time for automatic review."))
    }
}

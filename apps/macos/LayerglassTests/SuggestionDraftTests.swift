import Foundation
import Testing

@testable import Layerglass

/// Checks only the decisions about suggestion scope, conversation order, and in-place edits.
struct SuggestionDraftTests {
    private static let shop = ReviewProject(id: "shop", name: "Shop")
    private static let docs = ReviewProject(id: "docs", name: "Docs")
    private static let rows = [shop, docs].map {
        ProjectRow(preview: false, id: $0.id, name: $0.name, path: "~/\($0.id)", lastUsed: nil, tools: [])
    }

    private static func draft(
        _ number: UInt32, _ author: DraftAuthor, created: Int64, project: ReviewProject? = nil, global: Bool = false
    ) -> SuggestionDraft {
        SuggestionDraft(
            number: number, author: author, created: created, title: "Tax", cause: .noRule, why: "Missing", unverified: nil,
            reach: project == nil ? .global : .project, project: project,
            projectFiles: project == nil ? [] : [PlannedFile(path: "CLAUDE.md", change: "Include tax")],
            globalFiles: global ? [PlannedFile(path: "~/.claude/CLAUDE.md", change: "Check pricing")] : [])
    }

    private static func turn(_ number: UInt32, sent: Int64, _ status: TurnStatus = .answered(reply: "Done", draft: nil)) -> DialogueTurn {
        DialogueTurn(number: number, message: "Why?", scope: nil, sent: sent, status: status)
    }

    /// A suggestion with only a global change and quotes from two projects.
    private static func global() -> Suggestion {
        var item = ReviewSample.suggestion(.open)
        item.project = nil
        item.projectFiles = []
        item.quotes = [shop, docs, shop].map { project in
            Quote(session: ReviewedSession(id: project.id, title: "Checkout", project: project), turn: 0, time: 1, text: "Tax")
        }
        item.drafts = [draft(1, .review, created: 1, global: true)]
        return item
    }

    @Test func aGlobalSuggestionOffersEachQuotedProjectAsADraftForTheTool() {
        let choices = Self.global().scopes(in: Self.rows, drafting: true)
        #expect(choices.map(\.name) == ["Shop", "Docs", String(localized: "All projects")])
        #expect(choices.map(\.source) == [.tool, .tool, .shown])
        // No tool is available, or the project is no longer in the window.
        #expect(Self.global().scopes(in: Self.rows, drafting: false).map(\.source) == [.shown])
        #expect(Self.global().scopes(in: [], drafting: true).map(\.source) == [.shown])
    }

    @Test func earlierDraftsCanBeUsedAgainWithoutTheTool() {
        var item = Self.global()
        item.project = Self.shop
        item.projectFiles = [PlannedFile(path: "CLAUDE.md", change: "Include tax")]
        item.globalFiles = []
        item.drafts.append(Self.draft(2, .tool, created: 5, project: Self.shop))
        #expect(item.scopes(in: Self.rows, drafting: true).map(\.source) == [.shown, .tool, .earlier])
        // If the review proposed only a project change, the scope can't expand to all projects.
        item.drafts.removeFirst()
        #expect(item.scopes(in: Self.rows, drafting: true).map(\.source) == [.shown, .tool])
    }

    @Test func theDraftFollowsTheMessageThatProducedIt() {
        var item = Self.global()
        #expect(item.timeline(recent: 3) == [.draft])
        item.turns = [Self.turn(1, sent: 2), Self.turn(2, sent: 8)]
        #expect(item.timeline(recent: nil) == [.draft, .turn(1), .turn(2)])
        item.drafts.append(Self.draft(2, .tool, created: 5, project: Self.shop))
        #expect(item.timeline(recent: nil) == [.turn(1), .draft, .turn(2)])
        item.drafts.append(Self.draft(3, .user, created: 9, project: Self.shop))
        #expect(item.timeline(recent: nil) == [.turn(1), .turn(2), .draft])
        // The draft stays visible when earlier messages are collapsed.
        #expect(item.timeline(recent: 1) == [.turn(2), .draft])
        item.drafts = [Self.draft(1, .review, created: 1, global: true)]
        #expect(item.timeline(recent: 1) == [.draft, .turn(2)])
    }

    @Test func sendingAFailedMessageAgainShowsItOnce() {
        var item = Self.global()
        item.turns = [
            Self.turn(1, sent: 2, .failed(reason: .cancelled, detail: "")), Self.turn(2, sent: 3), Self.turn(3, sent: 4),
            Self.turn(4, sent: 5, .failed(reason: .offline, detail: "")),
        ]
        #expect(item.conversation.map(\.number) == [2, 3, 4])
        item.turns[1].message = "Shorter"
        #expect(item.conversation.map(\.number) == [1, 2, 3, 4])
    }

    @Test func onlyAnUnfinishedLastMessageBlocksOtherActions() {
        var item = Self.global()
        #expect(item.openTurn == nil)
        item.turns = [Self.turn(1, sent: 2), Self.turn(2, sent: 3, .running(step: nil))]
        #expect(item.openTurn?.number == 2)
        item.turns[1].status = .failed(reason: .cancelled, detail: "")
        #expect(item.openTurn == nil)
    }

    @Test func editsNeedAChangeAndKeepAtLeastOneFile() {
        var item = Self.global()
        item.globalFiles.append(PlannedFile(path: "~/.claude/rules/tax.md", change: "Round down"))
        var edit = DraftEdit(item, reach: .global)
        #expect(!edit.canSave && edit.canRemove)
        edit.texts[0] = "Check the price twice"
        #expect(edit.canSave)
        edit.texts[0] = " \n"
        #expect(!edit.canSave)
        edit.texts[0] = nil
        #expect(edit.canSave && !edit.canRemove)
    }

    @Test func aFailedMessageKeepsItsReasonUntilTheConversationMovesOn() {
        let item = Self.global()
        let action = ReviewAction.dialogue(item.id)
        var next = item
        #expect(action.applies(from: ReviewSample.state([item]), to: ReviewSample.state([next])))
        next.turns = [Self.turn(1, sent: 2)]
        #expect(!action.applies(from: ReviewSample.state([item]), to: ReviewSample.state([next])))
        next = item
        next.revision += 1
        #expect(!action.applies(from: ReviewSample.state([item]), to: ReviewSample.state([next])))
    }
}

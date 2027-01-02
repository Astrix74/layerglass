import Foundation
import Testing

@testable import Layerglass

@MainActor
struct ReviewNavigationTests {
    private func model() -> ImproveModel {
        ImproveModel(visits: ImproveVisits(tool: .codex), shown: [], clients: [:], reviews: ReviewCenter())
    }

    private func inventory(_ setups: [String], selected: String) -> ImproveInventory {
        let tool = Tool(
            id: .codex, version: nil, status: .installed,
            setups: setups.map {
                Setup(
                    id: $0, how: .default, home: "~/\($0)", global: "", provider: nil, providerIssue: nil, login: nil, kinds: [], files: [],
                    projects: [])
            })
        return ImproveInventory(tools: [tool], selected: [.codex: selected])
    }

    @Test func goingBackReturnsToTheSetupThatWasShownThere() {
        let model = model()
        model.apply(inventory(["one", "two"], selected: "one"))
        #expect(model.place == .init(tool: .codex, setup: "one"))
        model.show(.suggestions, suggestion: "A")
        model.openSuggestions(of: .codex, setup: "two")
        #expect(model.place == .init(tool: .codex, setup: "two", page: .suggestions))
        #expect(model.inventory.selected[.codex] == "two" && model.shown == [ShownSetup(tool: .codex, setup: "two")])
        model.move(by: -1)
        #expect(model.place == .init(tool: .codex, setup: "one", page: .suggestions, suggestion: "A"))
        #expect(model.inventory.selected[.codex] == "one")
        model.apply(inventory(["two"], selected: "two"))
        #expect(model.place == .init(tool: .codex, setup: "two", page: .suggestions))
    }

    @Test func goingToAnotherPageUnfoldsTheSidebarGroup() {
        let model = model()
        model.show(.suggestions)
        model.expanded = false
        model.find()
        #expect(model.place.page == .sessions && model.expanded)
        model.expanded = false
        model.open("session")
        model.openTool(.claudeCode)
        #expect(!model.expanded)
        for _ in 0..<3 { model.move(by: -1) }
        #expect(model.place.page == .suggestions && model.expanded)
    }

    @Test func anotherSetupAddedInFrontDoesNotReplaceTheOneBeingRead() {
        let model = model()
        model.apply(inventory(["one"], selected: "one"))
        model.open("session", turn: 3)
        model.apply(inventory(["zero", "one"], selected: "zero"))
        #expect(model.place == .init(tool: .codex, setup: "one", session: "session", turn: 3))
        #expect(model.inventory.selected[.codex] == "one")
    }

    @Test func thePageLooksTheSameAfterReadingAQuote() {
        let model = model()
        let item = ReviewSample.suggestion(.open)
        model.show(.suggestions, suggestion: item.id)
        model.look {
            $0.choose(.global, for: item)
            $0.quoted.insert(item.id)
            $0.list([item.id])
            $0.handle(item.id)
        }
        let look = model.place.look
        model.open("one", turn: 1)
        #expect(model.place.look == ImproveLook())
        model.move(by: -1)
        #expect(model.place.look == look && model.place.look.reach(for: item) == .global)
        var moved = item
        moved.project = ReviewProject(id: "other", name: "Other")
        #expect(model.place.look.reach(for: moved) == nil)
        model.show(.results)
        model.show(.suggestions)
        #expect(model.place.look == ImproveLook())
    }

    @Test func aDiscussionBelongsToOneExpandedSuggestionInHistory() {
        let model = model()
        model.show(.suggestions, suggestion: "first")
        model.look { $0.discussion = "first" }
        model.open("one", turn: 1)
        #expect(model.place.look.discussion == nil)
        model.move(by: -1)
        #expect(model.place.look.discussion == "first")
        model.expand("second")
        #expect(model.place.look.discussion == nil)
        model.look { $0.discussion = "second" }
        model.expand(nil)
        #expect(model.place.look.discussion == nil)
        model.expand("first")
        model.look {
            $0.discussion = "first"
            $0.handle("first")
        }
        #expect(model.place.look.discussion == nil)
    }

    @Test func aSentMessageLeavesItsFieldUnlessTheTextHasChanged() {
        let visits = ImproveVisits(tool: .codex)
        visits.unsent = ["first": "Use pnpm", "second": "Use pnpm"]
        visits.sent("Use pnpm", about: "first")
        #expect(visits.unsent == ["second": "Use pnpm"])
        visits.unsent["second"] = "Use pnpm here"
        visits.sent("Use pnpm", about: "second")
        #expect(visits.unsent == ["second": "Use pnpm here"])
    }

    @Test func aSuggestionCombinedWithAnotherIsReplacedEverywhereInTheHistory() {
        let model = model()
        model.show(.results, suggestion: "old")
        model.look {
            $0.list(["first", "old", "kept"])
            $0.handle("old")
        }
        model.show(.suggestions, suggestion: "old")
        model.visits.replace("old", with: "kept")
        #expect(model.place.suggestion == "kept" && model.place.look.merged.isEmpty)
        model.move(by: -1)
        #expect(model.place.suggestion == "kept")
        #expect(model.place.look.listed == ["first", "kept"])
        #expect(model.place.look.handled == ["kept"] && model.place.look.merged == ["kept"])
    }

    @Test func aRefreshBeforeTheCombinedIdArrivesKeepsThePlaceOfTheOldOne() {
        let model = model()
        model.show(.results)
        model.look {
            $0.list(["first", "old", "last"])
            $0.handle("old")
            $0.list(["first", "last"])
        }
        #expect(model.place.look.listed == ["first", "old", "last"])
        model.visits.replace("old", with: "kept")
        #expect(model.place.look.listed == ["first", "kept", "last"])
    }

    @Test func openingTheSamePageAgainMovesHandledSuggestionsAwayButKeepsTheirLook() {
        let model = model()
        model.show(.suggestions)
        model.look {
            $0.quoted.insert("a")
            $0.list(["a", "b"])
            $0.handle("a")
        }
        model.show(.suggestions)
        #expect(model.place.look.handled.isEmpty && model.place.look.quoted == ["a"])
    }

    @Test func aFolderChosenInConfigurationLeavesOtherToolsAndTheOldFolderInTheHistory() {
        let model = model()
        model.apply(inventory(["one", "two"], selected: "one"))
        model.show(.suggestions, suggestion: "A")
        model.openTool(.claudeCode)
        model.open("session", turn: 3)
        model.adopt(.init(tool: .codex, shown: [ShownSetup(tool: .codex, setup: "two")]))
        model.apply(inventory(["one", "two"], selected: "two"))
        #expect(model.place == .init(tool: .codex, setup: "two"))
        model.move(by: -1)
        #expect(model.place.tool == .claudeCode && model.place.session == "session" && model.place.turn == 3)
        model.move(by: -2)
        #expect(model.place == .init(tool: .codex, setup: "one", page: .suggestions, suggestion: "A"))
    }

    @Test func goingBackBeforeTheNewInventoryArrivesStillRemembersTheNewFolder() {
        let model = model()
        model.apply(inventory(["one", "two"], selected: "one"))
        model.show(.suggestions, suggestion: "A")
        model.adopt(.init(tool: .codex, shown: [ShownSetup(tool: .codex, setup: "two")]))
        model.move(by: -1)
        model.apply(inventory(["one", "two"], selected: "one"))
        #expect(model.place == .init(tool: .codex, setup: "one", page: .suggestions, suggestion: "A"))
        model.move(by: 1)
        #expect(model.place == .init(tool: .codex, setup: "two", page: .suggestions))
    }

    @Test func aSuggestionThatWasNotHandledGivesUpItsPlaceOnlyWhereItWasTried() {
        let model = model()
        model.show(.results)
        model.look { $0.handle("a") }
        model.visits.finish("a", handled: true)
        model.open("one")
        model.show(.results)
        model.look { $0.handle("a") }
        model.open("two")
        model.visits.finish("a", handled: false)
        model.move(by: -1)
        #expect(model.place.look.handled.isEmpty)
        model.move(by: -2)
        #expect(model.place.look.handled == ["a"])
    }

    @Test func aFailureOnlyUndoesTheAttemptThatHeldThePlace() {
        var look = ImproveLook()
        look.handle("a")
        look.finish("a", handled: true)
        look.handle("a")
        look.finish("a", handled: false)
        #expect(look.handled == ["a"])
        look.settle()
        look.handle("a")
        look.finish("a", handled: false)
        #expect(look.handled.isEmpty)
        look.handle("a")
        look.settle()
        look.finish("a", handled: false)
        #expect(look.handled.isEmpty)
    }

    @Test func anActionInProgressCannotStartAgainInTheSameWindow() {
        let visits = ImproveVisits(tool: .codex)
        let (here, there) = (ReviewPlace(tool: .codex, setup: "a", project: nil), ReviewPlace(tool: .codex, setup: "b", project: nil))
        for action in [ReviewAction.suggestion("a"), .run("a"), .dismiss("a")] {
            let started = visits.begin(action, in: here)
            let repeated = visits.begin(action, in: there)
            #expect(started && !repeated && visits.isRunning(action, in: there))
            visits.end(action, in: there)
            #expect(!visits.isRunning(action, in: here))
        }
        for action in [ReviewAction.review(nil), .schedule] {
            let started = visits.begin(action, in: here)
            let elsewhere = visits.begin(action, in: there)
            #expect(started && elsewhere)
            visits.end(action, in: there)
            #expect(visits.isRunning(action, in: here) && !visits.isRunning(action, in: there))
        }
    }

    @Test func aCancelledReviewReturnsItsSessionsOnceToTheScopeItCameFrom() {
        let visits = ImproveVisits(tool: .codex)
        let (here, there) = (ReviewPlace(tool: .codex, setup: "a", project: nil), ReviewPlace(tool: .codex, setup: "b", project: nil))
        var told = 0
        visits.didReturn = { told += 1 }
        visits.sent("one", of: ["x"], in: here)
        visits.sent("two", of: ["y", "z"], in: here)
        #expect(visits.hasSent("two", in: here) && !visits.hasSent("one", in: here) && !visits.hasSent("two", in: there))
        visits.cancelled("one", in: here)
        visits.cancelled("two", in: there)
        #expect(told == 0 && visits.takeReturned(in: here) == [])
        visits.cancelled("two", in: here)
        #expect(told == 1 && visits.takeReturned(in: there) == [])
        #expect(visits.takeReturned(in: here) == ["y", "z"] && visits.takeReturned(in: here) == [])
    }

    @Test func findIsDisabledWhenTheSessionListCannotRefreshAndReturnsOnRecovery() async {
        let model = model()
        let fixture = SessionFixture(noHandle: .init())
        model.install(fixture, inventory(["one"], selected: "one"))
        await model.listing.loading?.value
        #expect(model.canFind)
        model.find()
        fixture.fails.withLock { $0 = true }
        model.listing.reload()
        await model.listing.loading?.value
        #expect(!model.canFind && !model.finding)
        fixture.fails.withLock { $0 = false }
        model.listing.reload()
        await model.listing.loading?.value
        #expect(model.canFind && !model.finding)
        model.find()
        #expect(model.takeFind())
    }

    @Test func findReturnsToTheTimelineAndClosesOnlyACoveringPanel() async throws {
        let model = model()
        let fixture = SessionFixture(noHandle: .init())
        model.install(fixture, inventory(["one"], selected: "one"))
        model.open("a")
        let session = try #require(model.session)
        defer { session.close() }
        await session.reading?.value
        try #require(model.canFind && session.detail?.files.count == 1)
        for (filled, squeezed) in [(true, false), (false, true), (false, false)] {
            session.section = .timeline
            session.panel = .file(0)
            session.filled = filled
            session.squeezed = squeezed
            model.find()
            #expect(session.panel == ((filled || squeezed) ? nil : .file(0)))
            #expect(model.takeFind() && !model.takeFind())
        }
        session.section = .files
        session.panel = .file(0)
        session.filled = true
        model.find()
        #expect(session.section == .timeline && session.panel == nil)
        #expect(model.takeFind())
    }

    @Test func aListFindRequestIsConsumedOnce() {
        let model = model()
        model.find()
        #expect(model.takeFind() && !model.takeFind())
        #expect(model.place == .init(tool: .codex))
    }

    @Test func backAndForwardKeepTheExactSourceAndDestination() {
        let model = model()
        model.show(.suggestions, suggestion: "first")
        model.open("session", turn: 12)
        model.show(.results, suggestion: "other")
        #expect(model.windowTitle == ImproveSection.results.title)
        model.move(by: -1)
        #expect(model.place == .init(tool: .codex, session: "session", turn: 12))
        model.move(by: -1)
        #expect(model.place == .init(tool: .codex, page: .suggestions, suggestion: "first"))
        model.move(by: 2)
        #expect(model.place.suggestion == "other")
        model.openTool(.claudeCode)
        #expect(model.place == .init(tool: .claudeCode, page: .results))
    }

    @Test func firstScanRecomputesTheInventoryWhenSelectionChangesDuringTheRead() async throws {
        let model = model()
        let next = ShownSetup(tool: .codex, setup: "two")
        var calls = 0
        let inventory = try await model.currentInventory { shown in
            calls += 1
            if calls == 1 { model.adopt(.init(tool: .codex, shown: [next])) }
            return ImproveInventory(selected: [.codex: shown.first?.setup ?? "one"])
        }
        #expect(inventory.selected[.codex] == "two" && calls == 2)
    }

    @Test func changingScopeOrLosingTheToolClearsEveryDestination() {
        let model = model()
        model.open("one", turn: 4)
        model.adopt(.init(tool: .codex, shown: [ShownSetup(tool: .codex, setup: "work")]))
        #expect(model.place == .init(tool: .codex, setup: "work"))
        model.show(.suggestions, suggestion: "A")
        model.adopt(.init(tool: .codex, project: "other", shown: model.shown))
        #expect(model.place == .init(tool: .codex, setup: "work", project: "other", page: .suggestions))
        model.open("other", turn: 2)
        model.apply(ImproveInventory())
        #expect(model.place == .init(tool: nil, project: "other"))
        #expect(!model.readyToReview)
    }

    @Test func projectAndSetupChangesKeepTheSidebarPageWithoutReusingASuggestion() {
        let tool = ProjectTool(tool: .codex, setup: "work", used: true, lastUsed: nil, trust: nil)
        let project = ProjectRow(preview: false, id: "app", name: "App", path: "~/app", lastUsed: nil, tools: [tool])
        for page in [ImproveSection.suggestions, .results] {
            let model = self.model()
            model.show(page, suggestion: "previous")
            model.openProject(project)
            #expect(model.place == .init(tool: .codex, project: "app", page: page))
            model.show(page, suggestion: "next")
            model.show("work")
            #expect(model.place == .init(tool: .codex, setup: "work", project: "app", page: page))
            model.apply(ImproveInventory())
            #expect(model.place == .init(tool: nil, project: "app", page: page))
        }
    }

    @Test func notificationsDuringAReadOnlyRequestOneMorePass() throws {
        var reads = ReviewReads()
        let place = ReviewPlace(tool: .codex, setup: "a", project: nil)
        reads.show(place)
        let firstRequest = reads.next()
        let first = try #require(firstRequest)
        reads.refresh()
        reads.refresh()
        reads.show(place)
        let secondRequest = reads.next()
        let second = try #require(secondRequest)
        let extra = reads.next()
        #expect(first == second && extra == nil)
        reads.show(.init(tool: .codex, setup: "a", project: "b"))
        reads.show(place)
        #expect(reads.generation != first.1)
        let latest = reads.next()
        #expect(latest?.0 == place)
        reads.show(nil)
        reads.refresh()
        let retired = reads.next()
        #expect(retired == nil)
    }
}

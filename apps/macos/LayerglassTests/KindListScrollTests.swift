// Tests cancellation while waiting for the list width to settle and the page identity of scroll requests. `try?` used
// to swallow cancellation and leave the main thread spinning during continuous resizing.

import Testing

@testable import Layerglass

@MainActor
struct KindListScrollTests {
    @Test func leavingTheOpenedItemCancelsItsPendingListPosition() {
        let model = ConfigurationModel()
        // The first page is Overview. Start from an actual kind to test cancellation when switching back to Overview.
        model.choose(.kind(.claudeMd), of: .claudeCode)
        model.openItem("one")
        model.reveal = "one"
        model.panel.close()
        #expect(model.reveal == nil)

        model.openItem("two")
        model.reveal = "two"
        model.visit(.overview)
        #expect(model.navigation.current == .overview)
        #expect(model.reveal == nil)

        model.move(by: -1)
        #expect(model.reveal == "two")
        model.openItem("three")
        model.reveal = "three"
        model.choose(.kind(.skills), of: .claudeCode)
        #expect(model.reveal == nil)
    }

    @Test func cancellingAWidthWaitEndsItWithoutWaitingForMoreLayout() async {
        let resizing = ListResizing()
        resizing.note()
        let waiting = Task { try await resizing.still() }
        waiting.cancel()
        do {
            try await waiting.value
            Issue.record("the task should stop waiting for the list width to settle when canceled")
        } catch {
            #expect(error is CancellationError)
        }
    }

    @Test func aScrollRequestChangesWhenItsSetupPageKindOrPlacedTargetChanges() {
        let context = KindListContext(page: .tool(.claudeCode), tool: .claudeCode, setup: "one", tab: .kind(.skills))
        let pending = KindListScroll(context: context, wanted: "item", placed: nil)
        #expect(pending != KindListScroll(context: context, wanted: "item", placed: "item"))
        #expect(context != KindListContext(page: .tool(.claudeCode), tool: .claudeCode, setup: "two", tab: .kind(.skills)))
        #expect(context != KindListContext(page: .project("p"), tool: .claudeCode, setup: "one", tab: .kind(.skills)))
        #expect(context != KindListContext(page: .tool(.claudeCode), tool: .claudeCode, setup: "one", tab: .kind(.hooks)))
    }
}

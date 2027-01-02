// Clicking a list item starts a new detail path. Links inside the detail view extend that path, and closing the view
// clears its history.

import Testing

@testable import Layerglass

struct PanelStateTests {
    @MainActor @Test func longLinkChainsKeepTheRootAndReleaseUnreachableReadingState() {
        let model = ConfigurationModel()
        let root = PanelEntry.item("root")
        model.panel.open(root, after: false)
        model.panelMemory.offsets[root] = 12
        for index in 1...500 {
            let item = PanelEntry.item("link-\(index)")
            model.panel.open(item, after: true)
            model.panelMemory.offsets[item] = 10
            model.panelMemory.expandedValues[item] = ["value"]
            model.panelMemory.folders[item] = ["folder": true]
        }
        #expect(model.panel.entries.count == 100)
        #expect(model.panel.root == root)
        #expect(model.panel.entries[1] == .item("link-402"))
        #expect(model.panelMemory.offsets.count == 100)
        #expect(model.panelMemory.folders.count == 99)
        #expect(model.panelMemory.expandedValues.count == 99)
        while model.panel.canGoBack { model.panel.back() }
        #expect(model.panel.entries == [root])
        #expect(model.panelMemory.offsets == [root: 12])
        #expect(model.panelMemory.folders.isEmpty && model.panelMemory.expandedValues.isEmpty)
    }

    @MainActor @Test func returningThroughARepeatLinkKeepsTheStillReachableItem() {
        let model = ConfigurationModel()
        model.openItem("a")
        model.panelMemory.offsets[.item("a")] = 12
        model.openItem("b", after: true)
        model.openItem("a", after: true)
        model.panel.back()
        #expect(model.panelMemory.offsets[.item("a")] == 12)
        model.panel.close()
        #expect(model.panelMemory.offsets.isEmpty)
    }

    @Test func aRowStartsAgainAndALinkOpensAfterWhatIsShown() {
        var panel = PanelState()
        panel.open(.item("a"), after: false)
        panel.open(.file("f", lines: 2...3), after: true)
        #expect(panel.current == .file("f", lines: 2...3))
        #expect(panel.canGoBack)
        panel.back()
        #expect(panel.current == .item("a"))
        // Selecting an item from the list again should start a new path.
        panel.open(.item("b"), after: false)
        #expect(!panel.canGoBack)
    }

    @Test func openingAfterGoingBackDropsWhatCameAfter() {
        var panel = PanelState()
        panel.open(.item("a"), after: false)
        panel.open(.item("b"), after: true)
        panel.back()
        panel.open(.item("c"), after: true)
        panel.back()
        #expect(panel.current == .item("a"))
        #expect(!panel.canGoBack)
    }

    @Test func closingForgetsEverythingAndStopsFilling() {
        var panel = PanelState()
        panel.open(.item("a"), after: false)
        panel.filled = true
        panel.close()
        #expect(!panel.isOpen)
        #expect(!panel.filled)
    }

    @Test func showingTheSameThingAgainCountsWithoutTouchingTheHistory() {
        var panel = PanelState()
        panel.open(.file("f", lines: 3...3), after: false)
        panel.showAgain()
        panel.showAgain()
        #expect(panel.shownAgain == 2)
        #expect(panel.current == .file("f", lines: 3...3))
        #expect(!panel.canGoBack)
    }
}

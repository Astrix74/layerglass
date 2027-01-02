// Tests only the workspace's history policy. `NavigationTests` separately covers projects, configuration directories,
// and access to details.
import Testing

@testable import Layerglass

struct WorkspaceFoundationTests {
    @Test func branchingDiscardsForwardEntriesWithoutChangingAnotherSession() {
        var first = VisitHistory(1, capacity: 2)
        let second = VisitHistory(1, capacity: 2)
        first.append(2)
        first.append(3)
        first.move(by: -1)
        #expect(first.visited == [2])
        first.current = 20
        #expect(first.canGoForward)
        first.append(4)
        #expect(first.entries == [20, 4])
        #expect(!first.canGoForward)
        #expect(second.entries == [1])
    }

    @Test func invalidationIncludesForwardBranchAndKeepsAnExistingSelection() {
        var history = VisitHistory(1, capacity: 4)
        for page in [2, 3, 4] { history.append(page) }
        history.move(by: -1)
        history.updateAll { $0 *= 10 }
        history.removeAll(where: { $0 == 20 }, fallback: 0)
        #expect(history.current == 30)
        history.removeAll(where: { $0 == 30 }, fallback: 0)
        #expect(history.current == 10)
        history.removeAll(where: { $0 == 10 }, fallback: 0)
        #expect(history.current == 40)
        history.removeAll(where: { _ in true }, fallback: 0)
        #expect(history.current == 0)
        #expect(!history.canGoBack && !history.canGoForward)
    }
}

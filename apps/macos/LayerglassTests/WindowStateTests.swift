// Uses two modules independent of Configuration to check when the window shell starts them, how it switches between
// them, and whether late events still take effect after a module stops.
import Testing

@testable import Layerglass

@MainActor
struct WindowStateTests {
    /// The article row in the sidebar.
    private func article(of module: ReadingModule) -> SidebarItem {
        SidebarItem(module: module.id, page: ReadingSession.Page.article)
    }

    @Test func aModuleStartsOnlyAfterItIsOpened() {
        let first = ReadingModule(id: "first")
        let second = ReadingModule(id: "second")
        let window = WindowState(modules: [first, second])
        #expect(!window.hasSidebar && !first.running)
        window.reconcile()
        #expect(window.hasSidebar && first.running && !second.running)
        window.suspend()
        window.suspend()
        #expect(!first.running && !window.hasSidebar)
        window.resume()
        window.resume()
        #expect(first.starts == 2 && second.starts == 0)
    }

    @Test func choosingARowOfAnotherModuleSwitchesToItAndEndsTheSearch() throws {
        let first = ReadingModule(id: "first")
        let second = ReadingModule(id: "second")
        let window = WindowState(modules: [first, second])
        window.reconcile()
        var left = 0
        window.didLeaveModule = { left += 1 }
        first.searching = true
        window.selection.wrappedValue = article(of: second)
        #expect(window.current === second && !first.searching && left == 1)
        #expect(second.session?.history.current == .article)
        // Both modules keep running, each with its own history.
        #expect(first.running && first.session?.history.current == .list)
        #expect(window.selection.wrappedValue == article(of: second))
        window.suspend()
        #expect(!first.running && !second.running)
        window.resume()
        #expect(window.current === second && first.starts == 2 && second.starts == 2)
    }

    @Test func aLateSelectionDoesNotReachTheNextSession() {
        let module = ReadingModule(id: "reading")
        let window = WindowState(modules: [module])
        window.reconcile()
        let old = window.selection
        window.suspend()
        window.resume()
        old.wrappedValue = article(of: module)
        #expect(module.session?.history.current == .list)
        window.selection.wrappedValue = nil
        #expect(module.session?.history.current == .list)
        window.selection.wrappedValue = article(of: module)
        #expect(module.session?.history.current == .article)
    }

    @Test func turningOffTheCurrentModuleShowsAnotherAvailableOne() {
        let first = ReadingModule(id: "first")
        let second = ReadingModule(id: "second")
        let window = WindowState(modules: [first, second])
        window.reconcile()
        first.enabled = false
        window.reconcile()
        #expect(window.current === second && second.running && !first.running)
        window.open(first)
        #expect(window.current === second)
        second.enabled = false
        window.reconcile()
        #expect(!window.hasSidebar)
    }
}

// Uses a module independent of Configuration to check how the system sidebar and toolbar respond to window state. The
// window exists only in memory and never appears onscreen.
import AppKit
import SwiftUI
import Testing

@testable import Layerglass

@MainActor
struct WindowLayoutTests {
    /// A window with its sidebar and toolbar installed.
    @MainActor private struct Parts {
        let module: ReadingModule
        let state: WindowState
        let split: WindowSplit
        let toolbar: WindowToolbar
        let window: NSWindow

        var sidebar: NSSplitViewItem { split.splitViewItems[0] }
        func item(_ id: String) -> NSToolbarItem? { window.toolbar?.items.first { $0.itemIdentifier.rawValue == id } }
        func button(_ id: String) -> NSButton? { item(id)?.view as? NSButton }
        var history: NSToolbarItemGroup? { item("toolbar:history") as? NSToolbarItemGroup }
    }

    private func parts(openSettings: @escaping () -> Void = {}) -> Parts {
        let module = ReadingModule(id: "reading")
        let state = WindowState(modules: [module])
        let split = WindowSplit(state: state, sidebar: NSView(), page: NSView())
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
            styleMask: [.titled, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        split.view.frame = NSRect(x: 0, y: 0, width: 1280, height: 800)
        window.contentViewController = split
        let toolbar = WindowToolbar(state: state, openSettings: openSettings)
        toolbar.install(in: window, split: split)
        window.layoutIfNeeded()
        return Parts(module: module, state: state, split: split, toolbar: toolbar, window: window)
    }

    /// State changes take effect the next time the main thread runs queued tasks.
    private func soon(_ condition: () -> Bool) async throws -> Bool {
        for _ in 0..<100 {
            if condition() { return true }
            try await Task.sleep(for: .milliseconds(10))
        }
        return condition()
    }

    @Test func theSidebarFollowsTheModulesAndTheUser() async throws {
        let parts = parts()
        #expect(parts.sidebar.isCollapsed)
        parts.state.reconcile()
        #expect(try await soon { !parts.sidebar.isCollapsed })
        // Both the system sidebar button and the menu command change only the state.
        parts.split.toggleSidebar(nil)
        #expect(!parts.state.sidebarVisible)
        #expect(try await soon { parts.sidebar.isCollapsed })
        parts.state.sidebarVisible = true
        #expect(try await soon { !parts.sidebar.isCollapsed })
        // Dragging the divider all the way closed updates the state too.
        parts.sidebar.isCollapsed = true
        #expect(!parts.state.sidebarVisible)
    }

    @Test func hidingTheWindowKeepsTheSidebarAsItWas() async throws {
        let parts = parts()
        parts.state.reconcile()
        #expect(try await soon { !parts.sidebar.isCollapsed })
        parts.state.suspend()
        try await Task.sleep(for: .milliseconds(100))
        #expect(!parts.sidebar.isCollapsed && parts.state.sidebarVisible)
        parts.state.resume()
        try await Task.sleep(for: .milliseconds(100))
        #expect(!parts.sidebar.isCollapsed)
    }

    @Test func theToolbarFollowsTheCurrentModule() async throws {
        let parts = parts()
        #expect(parts.item("toolbar:controls")?.isHidden == true && parts.history?.isHidden == true)
        #expect(parts.button("search:open")?.isEnabled == false)
        #expect(parts.button("settings:open")?.isEnabled == true)
        parts.state.reconcile()
        #expect(try await soon { parts.button("search:open")?.isEnabled == true })
        #expect(parts.window.title == "Library" && parts.history?.isHidden == false)
        #expect(parts.history?.subitems.map(\.isEnabled) == [false, false])
        parts.module.session?.history.append(.article)
        #expect(try await soon { parts.history?.subitems.map(\.isEnabled) == [true, false] })
        #expect(parts.window.title == "Article")
    }

    @Test func searchingDisablesEverythingExceptSettings() async throws {
        let parts = parts()
        parts.state.reconcile()
        #expect(try await soon { parts.button("search:open")?.isEnabled == true })
        parts.module.session?.history.append(.article)
        parts.button("search:open")?.performClick(nil)
        #expect(parts.module.searching)
        #expect(try await soon { parts.button("search:open")?.isEnabled == false })
        #expect(parts.history?.subitems.map(\.isEnabled) == [false, false])
        let toggle = try #require(parts.item(NSToolbarItem.Identifier.toggleSidebar.rawValue))
        #expect(!toggle.isEnabled)
        parts.module.searching = false
        #expect(try await soon { parts.history?.subitems.map(\.isEnabled) == [true, false] })
        #expect(toggle.isEnabled)
    }

    @Test func settingsOpensFromTheToolbar() {
        var opened = 0
        let parts = parts { opened += 1 }
        parts.button("settings:open")?.performClick(nil)
        #expect(opened == 1)
    }
}

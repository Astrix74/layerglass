// Checks how the Settings window grows and shrinks with its content. Height changes take effect immediately while the
// window is hidden. Only the animation test displays a window, and that window is fully transparent.
import AppKit
import Testing

@testable import Layerglass

@MainActor
struct SettingsWindowTests {
    /// A Settings window that opens at its normal height in the center of the screen.
    private func opened() -> SettingsWindow {
        let window = SettingsWindow(
            contentRect: NSRect(x: 0, y: 0, width: Layout.settingsWidth, height: Layout.settingsHeight),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.center()
        return window
    }

    @Test func theWindowFollowsItsContentAndKeepsItsTop() {
        let window = opened()
        let before = window.frame
        window.fit(Layout.settingsHeight + 100.5)
        #expect(window.frame.height == before.height + 101)
        #expect(window.frame.maxY == before.maxY && window.frame.minX == before.minX && window.frame.width == before.width)
        window.fit(Layout.settingsHeight)
        #expect(window.frame == before)
    }

    /// Collapsing immediately after expansion returns the window to its original height without leaving it at the
    /// expanded height.
    @Test func aNewHeightReplacesTheOneStillMoving() async throws {
        let window = opened()
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.orderBack(nil)
        defer { window.close() }
        let before = window.frame
        window.fit(Layout.settingsHeight + 150)
        window.fit(Layout.settingsHeight)
        try await Task.sleep(for: .seconds(Motion.moveSeconds * 2))
        #expect(window.frame == before)
    }

    @Test func aLongListScrollsInsideTheWindow() throws {
        let window = opened()
        let bar = window.frame.height - Layout.settingsHeight
        window.fit(5000)
        #expect(window.frame.height < 700)
        // Near the bottom of the screen, the window's lower edge stays onscreen without shrinking the window below its
        // usual height.
        let screen = try #require(window.screen).visibleFrame
        window.fit(Layout.settingsHeight)
        window.setFrameOrigin(NSPoint(x: window.frame.minX, y: screen.minY + 50))
        window.fit(5000)
        #expect(window.frame.minY == screen.minY && window.frame.height == Layout.settingsHeight + bar + 50)
    }
}

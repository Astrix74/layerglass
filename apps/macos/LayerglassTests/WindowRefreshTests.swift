// Uses an isolated notification center to verify that app activation and system wake use the same refresh path. The
// machine stays awake throughout the test.
import AppKit
import Combine
import Testing

@testable import Layerglass

@MainActor
struct WindowRefreshTests {
    @Test func aSearchRestoresOnlyItsOwnFieldEditor() {
        let checks = SearchTextChecks()
        let input = NSTextView()
        input.isFieldEditor = true
        input.enabledTextCheckingTypes = NSTextCheckingResult.CheckingType.spelling.rawValue
        let original = input.enabledTextCheckingTypes
        #expect(original != 0)
        checks.begin(input)
        checks.begin(input)
        checks.restore(NSTextView())
        #expect(input.enabledTextCheckingTypes == 0)
        checks.restore(input)
        #expect(input.enabledTextCheckingTypes == original)
        checks.begin(input)
        checks.restore()
        #expect(input.enabledTextCheckingTypes == original)
    }

    @Test func searchReleasesFocusBeforeRemovalAndLeavesOtherRespondersAlone() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 100),
            styleMask: [.titled], backing: .buffered, defer: false)
        let editor = NSTextView()
        editor.isFieldEditor = true
        let other = NSTextView()
        window.contentView?.addSubview(editor)
        window.contentView?.addSubview(other)
        let checks = SearchTextChecks()
        #expect(window.makeFirstResponder(editor))
        checks.begin(editor)
        checks.finish()
        #expect(window.firstResponder !== editor)
        #expect(window.makeFirstResponder(other))
        checks.begin(editor)
        checks.finish()
        #expect(window.firstResponder === other)
    }

    @Test func wakingWhileLayerglassIsAlreadyActiveRequestsAnotherRefresh() {
        let application = NotificationCenter()
        let workspace = NotificationCenter()
        var received: [Notification.Name] = []
        let subscription = LayerglassApp.refreshEvents(application: application, workspace: workspace)
            .sink { received.append($0.name) }
        defer { subscription.cancel() }
        application.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        workspace.post(name: NSWorkspace.didWakeNotification, object: nil)
        application.post(name: NSWorkspace.didWakeNotification, object: nil)
        #expect(received == [NSApplication.didBecomeActiveNotification, NSWorkspace.didWakeNotification])
    }
}

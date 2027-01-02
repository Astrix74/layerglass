// Measures how long the app stops responding during continuous scrolling through a long list. The app and native
// control window run in sequence on the same virtual machine with identical data and scroll wheel events. We avoid
// counting frames from a screen recording because recording alone saturates the virtual machine's display processing.
// Even a simple native list drops to 20 frames per second, making comparisons meaningless.
import AppKit

/// Opens a list of 250 skills, scrolls back and forth and reports the longest wait in each segment.
enum Scrolling {
    /// The number of rows in the list.
    static let rows = 250
    /// The number of scrolling segments in each direction. The first is for warmup.
    private static let rounds = 6
    /// The number of scroll wheel events in a segment, at 60 per second for 2.5 seconds.
    private static let events = 150

    /// Clicks Skills and starts scrolling once the list appears. The window under test is `window` and its app is
    /// `process`.
    static func run(window: AXUIElement, process: AXUIElement) throws {
        let kind = try window.expect("kind:skills").bounds()
        click(CGPoint(x: kind.midX, y: kind.midY))
        _ = try window.expect("row:sample-1")
        Thread.sleep(forTimeInterval: 1.5)
        let page = try window.bounds()
        // Aim at the middle of the content to the right of the sidebar, where the list receives scroll wheel events.
        let middle = CGPoint(x: page.minX + 700, y: page.midY)
        CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: middle, mouseButton: .left)?
            .post(tap: .cghidEventTap)
        for round in 0..<rounds {
            for (name, step) in [("down", Int32(-40)), ("up", Int32(40))] {
                let probe = ResponseProbe(process)
                for _ in 0..<events {
                    let event = CGEvent(
                        scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: step, wheel2: 0, wheel3: 0)
                    event?.location = middle
                    event?.post(tap: .cghidEventTap)
                    Thread.sleep(forTimeInterval: 1.0 / 60)
                }
                print("scroll", name, round, try probe.stop())
                fflush(stdout)
                Thread.sleep(forTimeInterval: 0.6)
            }
        }
    }

    /// Clicks the left mouse button once at screen coordinates `point`.
    private static func click(_ point: CGPoint) {
        for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?
                .post(tap: .cghidEventTap)
        }
    }
}

/// Repeatedly asks the app whether it's in the foreground and records the longest wait. The app's main thread answers
/// more slowly when busy with layout and drawing.
private final class ResponseProbe: @unchecked Sendable {
    /// Protects the next two values because the queries run on a separate thread.
    private let lock = NSLock()
    /// The longest wait in milliseconds, or 0 until the first response.
    private var longest = 0.0
    /// Becomes false when polling stops.
    private var asking = true
    /// Signals when the last query finishes.
    private let finished = DispatchSemaphore(value: 0)

    /// Starts polling immediately.
    init(_ process: AXUIElement) {
        nonisolated(unsafe) let target = process
        Thread.detachNewThread { [self] in
            while lock.withLock({ asking }) {
                let start = ProcessInfo.processInfo.systemUptime
                let answered = target.value("AXFrontmost") as? Bool == true
                let wait = (ProcessInfo.processInfo.systemUptime - start) * 1000
                if answered { lock.withLock { longest = max(longest, wait) } }
                Thread.sleep(forTimeInterval: 0.002)
            }
            finished.signal()
        }
    }

    /// Stops polling and returns the longest wait for a reply confirming the app was in front. Rejects segments with no
    /// such reply.
    func stop() throws -> Double {
        lock.withLock { asking = false }
        finished.wait()
        guard longest > 0 else { throw Check("no answer while scrolling") }
        return longest
    }
}

// Performs interactions in the window under test and times actions and refreshes separately.
import AppKit

extension Profile {
    /// Each group starts on Claude's Overview and takes samples after the same Overview settles again.
    enum Operation: String {
        case tools, details, search, resize, source, refresh
        /// The native control window supports switching tools, choosing another kind in the sidebar and switching back.
        case reference

        /// The actions run one at a time in grouped diagnostics, excluding the control window group.
        static let groups: [Operation] = [.tools, .details, .search, .resize, .source, .refresh]
    }

    /// Clicks the actual center of each sidebar row and uses AXPress for buttons. Allows each action to settle and
    /// verifies its target element. Excludes the first warmup round from percentiles.
    static func exercise(
        _ window: AXUIElement, pid: pid_t, index: Int, frames: WindowFrames, settings: URL, objects: Bool, only: Operation? = nil
    ) throws {
        func active() throws {
            let process = AXUIElementCreateApplication(pid)
            if process.value("AXFrontmost") as? Bool != true {
                _ = AXUIElementSetAttributeValue(process, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
                try waitUntil("focus") { process.value("AXFrontmost") as? Bool == true }
                Thread.sleep(forTimeInterval: 0.4)
            }
            guard process.value("AXFrontmost") as? Bool == true else { throw Check("lost focus") }
        }
        func mouse(_ type: CGEventType, _ point: CGPoint) {
            CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
        }
        // Check foreground status before starting the timer so the timer's own accessibility round trip doesn't count
        // toward keyboard response time.
        func key(_ number: CGKeyCode, text: String = "") {
            for down in [true, false] {
                let event = CGEvent(keyboardEventSource: nil, virtualKey: number, keyDown: down)
                if !text.isEmpty {
                    let units = Array(text.utf16)
                    event?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
                }
                event?.post(tap: .cghidEventTap)
            }
        }
        func measure(_ name: String, next: String, perform: () throws -> Void) throws {
            try active()
            frames.begin(query: name == "query")
            try perform()
            Thread.sleep(forTimeInterval: 0.65)
            // The Health button has the same ID before and after a refresh. Its old label can't signal completion of
            // this round.
            if name == "refresh" {
                let suffix = index.isMultiple(of: 2) ? "1 finding" : "No issues found in checked sources"
                try waitUntil("updated health") {
                    if window.find(next)?.labels.contains(where: { $0.hasSuffix(suffix) }) == true { return true }
                    frames.missingTarget()
                    return false
                }
                Thread.sleep(forTimeInterval: 0.25)
            }
            var expected: AXUIElement?
            try waitUntil(next) {
                expected = window.find(next)
                if expected == nil { frames.missingTarget() }
                return expected != nil
            }
            guard let target = expected else { throw Check(next) }
            if name == "search:open", target.value("AXFocused") as? Bool != true { throw Check("search focus") }
            if name == "query", window.find("search:field")?.value("AXValue") as? String != "trial" {
                throw Check("incomplete query")
            }
            let match: CGRect
            let host = try window.bounds()
            if name == "resize" {
                // SCStream still outputs 1280 × 800 frames. Sample the central content shared by both layouts,
                // excluding the sidebar and padding on either side.
                guard host.width == 960, host.height == 800 else { throw Check("window did not resize") }
                match = CGRect(x: 440, y: 90, width: 470, height: 580)
            } else {
                guard host.width == 1280, host.height == 800 else { throw Check("query window") }
                match = try target.bounds().offsetBy(dx: -host.minX, dy: -host.minY)
            }
            try frames.end(name, index, match: match)
            if objects { try sampleObjects(pid, after: name, index: index) }
        }
        func select(_ name: String, next: String, metric: String? = nil) throws {
            // Open the native menu and find the item first. Start timing the moment the item is selected. Searching the
            // window's accessibility tree takes longer with more content and must stay out of the app's time. The menu
            // item may be in a separate accessibility hierarchy outside the window.
            if name == "Codex" || name == "Claude Code" {
                let menu = try window.expect("toolbar:tools")
                try active()
                guard AXUIElementPerformAction(menu, kAXPressAction as CFString) == .success else { throw Check(name) }
                let item = try AXUIElementCreateApplication(pid).expect(name)
                try measure(name, next: next) {
                    guard AXUIElementPerformAction(item, kAXPressAction as CFString) == .success else { throw Check(name) }
                }
                return
            }
            let control = try window.expect(name)
            if name.hasPrefix("kind:") {
                let box = try control.bounds()
                let point = CGPoint(x: box.midX, y: box.midY)
                guard try window.bounds().contains(point) else { throw Check("offscreen control") }
                try active()
                mouse(.mouseMoved, point)
                Thread.sleep(forTimeInterval: 0.4)
                try measure(metric ?? name, next: next) {
                    mouse(.leftMouseDown, point)
                    mouse(.leftMouseUp, point)
                }
            } else {
                try measure(name, next: next) {
                    guard AXUIElementPerformAction(control, kAXPressAction as CFString) == .success else { throw Check(name) }
                }
            }
        }
        if only == nil || only == .tools || only == .reference {
            try select("Codex", next: "overview:codex")
            try select("Claude Code", next: "overview:claudeCode")
        }
        if only == .reference {
            try select("kind:mcp", next: "row:trial")
            try select("kind:summary", next: "overview:claudeCode")
        }
        if only == nil || only == .details {
            try select("kind:mcp", next: "row:trial")
            try select("row:trial", next: "detail:verification")
            try select("detail:verification", next: "detail:guidance")
            try select("kind:summary", next: "overview:claudeCode")
        }
        if only == nil || only == .search {
            try select("search:open", next: "search:field")
            try measure("query", next: "match") { key(17, text: "trial") }
            try active()
            key(53)
            Thread.sleep(forTimeInterval: 0.55)
            guard window.find("search:field") == nil else { throw Check("close search") }
        }
        if only == nil || only == .resize {
            // After shrinking the window, confirm that it reports the requested size before restoring the common frame
            // capture scale.
            func resize(_ width: CGFloat) throws {
                var size = CGSize(width: width, height: 800)
                guard let value = AXValueCreate(.cgSize, &size),
                    AXUIElementSetAttributeValue(window, "AXSize" as CFString, value) == .success
                else { throw Check("resize") }
            }
            try measure("resize", next: "overview:claudeCode") { try resize(960) }
            try resize(1280)
            Thread.sleep(forTimeInterval: 0.5)
        }
        if only == nil || only == .source {
            // Verify that the regular source row actually appears. Return to Overview before replacing settings again.
            try select("kind:allFiles", next: "file:CLAUDE.md")
            try select("file:CLAUDE.md", next: "source")
            try active()
            key(53)
            Thread.sleep(forTimeInterval: 0.4)
            guard window.find("source") == nil else { throw Check("close source") }
            try select("kind:summary", next: "overview:claudeCode", metric: "return:files")
        }
        if only == nil || only == .refresh {
            let broken = index.isMultiple(of: 2)
            try measure("refresh", next: "overview:health:claudeCode") {
                try Data((broken ? "{" : "{}").utf8).write(to: settings, options: .atomic)
            }
            let health = try window.expect("overview:health:claudeCode")
            guard health.labels.contains(where: { $0.hasSuffix("1 finding") }) == broken else { throw Check("health count") }
        }
    }

    /// Uses a separate process for each size. After warmup, measures from atomic replacement to the first frame with
    /// the correct Health row.
    static func refreshScale(window: AXUIElement, settings: URL, amount: Int, frames: WindowFrames, cadence: Bool) throws {
        let region = try window.bounds()
        guard region.width == 1280, region.height == 800 else { throw Check("size") }
        let healthID = "overview:health:claudeCode"
        let healthy = "No issues found in checked sources"
        let issue = "1 finding"
        guard try window.expect(healthID).labels.contains(where: { $0.hasSuffix(healthy) }) else { throw Check("initial label") }
        // A separate core process finding every file doesn't prove the window displays the same number. Verify each
        // round outside the timed interval.
        func verifySkills(broken: Bool) throws {
            // Broken settings can change which plugins qualify. Don't report the previous visible count as this round's
            // complete result.
            let expected = broken ? "Check incomplete" : String(amount)
            guard window.find("kind:skills")?.labels.contains(expected) == true else {
                throw Check("unexpected visible skill state")
            }
        }
        try verifySkills(broken: false)
        // Alternate between valid and broken settings on odd and even rounds. The accessibility tree confirms the
        // result and captured frames establish when it actually appears.
        for index in 0...30 {
            try autoreleasepool {
                let broken = index.isMultiple(of: 2)
                let expected = broken ? issue : healthy
                if cadence { Thread.sleep(forTimeInterval: 15) }
                frames.begin()
                try Data((broken ? "{" : "{}").utf8).write(to: settings, options: .atomic)
                Thread.sleep(forTimeInterval: 0.65)
                var element = window.find(healthID)
                try waitUntil("changed label") {
                    if let button = element, button.labels.contains(where: { $0.hasSuffix(expected) }) { return true }
                    frames.missingTarget()
                    Thread.sleep(forTimeInterval: 0.05)
                    element = window.find(healthID)
                    return false
                }
                guard let element else { throw Check("no health") }
                Thread.sleep(forTimeInterval: 0.35)
                let row = try element.bounds().offsetBy(dx: -region.minX, dy: -region.minY)
                try frames.end("health-\(amount)", index, match: row)
                try verifySkills(broken: broken)
            }
        }
    }
}

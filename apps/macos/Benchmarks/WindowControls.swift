// Finds controls in the window under test through the Accessibility API and reports the action name on timeout.
import AppKit

/// Errors name the step and may include window dimensions or round numbers. They never print interface text or file
/// contents.
struct Check: Error, CustomStringConvertible {
    let description: String
    /// Records the step that failed.
    init(_ message: String) { description = message }
}

/// Bounds each wait so a missing window can't hang the run indefinitely.
func waitUntil(_ name: String, ready: () -> Bool) throws {
    let deadline = ContinuousClock.now + .seconds(12)
    while !ready() {
        if ContinuousClock.now > deadline { throw Check("timeout \(name)") }
        Thread.sleep(forTimeInterval: 0.005)
    }
}

/// Runs bounded queries on the specified process's accessibility tree. Accesses it only before and after actions to
/// avoid competing with first-frame drawing.
extension AXUIElement {
    /// Reads one accessibility attribute.
    func value(_ name: String) -> CFTypeRef? {
        var result: CFTypeRef?
        guard AXUIElementCopyAttributeValue(self, name as CFString, &result) == .success else { return nil }
        return result
    }

    /// Finds controls by ID and checks menu items and source text against known sample content.
    func find(_ name: String, depth: Int = 0) -> AXUIElement? {
        guard depth < 36 else { return nil }
        if value("AXIdentifier") as? String == name { return self }
        if name == "Codex" || name == "Claude Code", value("AXRole") as? String == "AXMenuItem",
            labels.contains(name)
        {
            return self
        }
        // Regular source text has no search row marker. Confirm that the native text area contains the synthetic body
        // before looking back for its matching frame.
        if name == "source", value("AXRole") as? String == "AXTextArea",
            (value("AXValue") as? String)?.contains("Keep the project instructions") == true
        {
            return self
        }
        // Check the first server in the synthetic fixture. Reject files or text elsewhere that happen to contain
        // "trial".
        if name == "match", value("AXRole") as? String == "AXButton",
            value("AXSelected") as? Bool == true,
            labels.contains("trial, MCP · Personal, Claude Code")
        {
            return self
        }
        for child in value("AXChildren") as? [AXUIElement] ?? [] {
            if let result = child.find(name, depth: depth + 1) { return result }
        }
        return nil
    }

    var labels: [String] { ["AXTitle", "AXDescription", "AXValue"].compactMap { value($0) as? String } }

    /// Waits for the specified control to appear.
    func expect(_ name: String) throws -> AXUIElement {
        var result: AXUIElement?
        try waitUntil(name) {
            result = find(name)
            return result != nil
        }
        guard let result else { throw Check(name) }
        return result
    }

    /// Returns the control's position and size on screen.
    func bounds() throws -> CGRect {
        guard let origin = value("AXPosition"), let size = value("AXSize"),
            CFGetTypeID(origin) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID()
        else { throw Check("missing bounds") }
        var p = CGPoint.zero
        var s = CGSize.zero
        guard AXValueGetValue(origin as! AXValue, .cgPoint, &p), AXValueGetValue(size as! AXValue, .cgSize, &s),
            s.width > 0, s.height > 0
        else { throw Check("empty bounds") }
        return CGRect(origin: p, size: s)
    }
}

// WorkspaceWindow installs this hit test. It searches the current window's exposed accessibility tree for a visible
// child under the pointer only if AppKit returns empty window space or an out-of-bounds scroll view. The system still
// dispatches mouse and keyboard events.
import SwiftUI

/// Keeps the same host and two native scroll viewports as columns open and close.
final class WorkspaceHost<Content: View>: NSHostingView<Content> {
    /// Preserves any specific control the system already found. Doesn't route points outside the accessibility tree to
    /// the current window's content.
    override func accessibilityHitTest(_ point: NSPoint) -> Any? {
        WorkspaceHitTesting.resolve(super.accessibilityHitTest(point), point: point, content: self)
    }
}

/// Checks only control roles, screen positions and children. Never reads text or retains window objects.
@MainActor private enum WorkspaceHitTesting {
    /// The system may target the scroll view's bounds from before it narrowed or treat a point in the right column as
    /// empty window space.
    static func resolve(_ hit: Any?, point: NSPoint, content: NSView) -> Any? {
        guard let window = content.window, window.attachedSheet == nil,
            window.convertToScreen(content.convert(content.bounds, to: nil)).contains(point)
        else { return hit }
        if let hit {
            let element = hit as AnyObject
            let role = element.accessibilityRole?()
            if role != .window && role != .group && role != .splitGroup && element !== content {
                guard role == .scrollArea, let frame = element.accessibilityFrame?(), !frame.contains(point)
                else { return hit }
            }
        }
        var visited = Set<ObjectIdentifier>()
        return descendant(of: content, at: point, visited: &visited) ?? hit
    }

    /// Narrows the search one level at a time using the current frames of accessible children. The detail overlay added
    /// last takes precedence. Rows scrolled out of view can't extend hit testing beyond their parent's bounds.
    private static func descendant(
        of parent: AnyObject, at point: NSPoint,
        visited: inout Set<ObjectIdentifier>
    ) -> AnyObject? {
        guard visited.insert(ObjectIdentifier(parent)).inserted else { return nil }
        for item in (parent.accessibilityChildren?() ?? []).reversed() {
            let child = item as AnyObject
            guard let frame = child.accessibilityFrame?(), frame.contains(point) else { continue }
            if let match = descendant(of: child, at: point, visited: &visited) { return match }
            if let role = child.accessibilityRole?(), role != .group && role != .splitGroup { return child }
        }
        return nil
    }
}

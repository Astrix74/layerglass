// The window has a system sidebar on the left and the current module's page on the right. The sidebar spans the full
// height of the window. The system supplies its material, rounded corners, and collapse animation.
import AppKit
import SwiftUI

/// `WindowState` tracks sidebar visibility. The toolbar button, menu command, and divider drag all update the same
/// value to keep the split view and window state in sync.
final class WindowSplit: NSSplitViewController {
    private let state: WindowState
    private let sidebar: NSSplitViewItem
    private let page: NSSplitViewItem
    /// Detects when the user collapses the sidebar by dragging the divider all the way to the edge.
    private var collapsing: NSKeyValueObservation?
    /// Set the initial sidebar width only once to preserve the width the user chooses by dragging the divider.
    private var placed = false
    /// Whether any module was running at the last update. The sidebar appears immediately when modules start. Only
    /// subsequent user actions to expand or collapse it animate.
    private var hadModules = false
    /// Called when the page width or sidebar visibility changes. The toolbar uses the current page width and the
    /// sidebar's collapsed state to determine how much room the path can take.
    var didResize: ((CGFloat, Bool) -> Void)?

    /// The window supplies `sidebar` and `page` as the contents of the two columns.
    init(state: WindowState, sidebar: NSView, page: NSView) {
        self.state = state
        self.sidebar = NSSplitViewItem(sidebarWithViewController: Self.controller(sidebar))
        self.page = NSSplitViewItem(viewController: Self.controller(page))
        super.init(nibName: nil, bundle: nil)
        self.sidebar.minimumThickness = Layout.sidebarMinWidth
        self.sidebar.maximumThickness = Layout.sidebarMaxWidth
        // Both columns fit at the minimum window width. Keep the user's visibility choice by preventing the sidebar
        // from collapsing automatically as the window shrinks.
        self.sidebar.canCollapseFromWindowResize = false
        self.page.minimumThickness = Layout.pageMinWidth
        self.sidebar.isCollapsed = true
        addSplitViewItem(self.sidebar)
        addSplitViewItem(self.page)
    }

    /// Instances are created only in code.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Wraps the view in the view controller the system split view requires for each column.
    private static func controller(_ view: NSView) -> NSViewController {
        let controller = NSViewController()
        controller.view = view
        return controller
    }

    /// Starts tracking state and observing divider drags once the view loads.
    override func viewDidLoad() {
        super.viewDidLoad()
        follow(self) { split in split.update() }
        // The system delivers this notification on the main thread.
        collapsing = sidebar.observe(\.isCollapsed) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.recordCollapse() }
        }
    }

    /// Sets the sidebar width on the first layout pass. The system default uses a fraction of the window width and
    /// leaves the sidebar too narrow.
    override func viewDidLayout() {
        super.viewDidLayout()
        guard !placed, !sidebar.isCollapsed, view.bounds.width > 0 else { return }
        placed = true
        splitView.setPosition(Layout.sidebarIdealWidth, ofDividerAt: 0)
    }

    /// Called when the window resizes, the user drags the divider, or the sidebar collapses.
    override func splitViewDidResizeSubviews(_ notification: Notification) {
        super.splitViewDidResizeSubviews(notification)
        didResize?(page.viewController.view.frame.width, sidebar.isCollapsed)
    }

    /// Expands or collapses the sidebar to match the window state. All modules stop while the window is hidden. Leave
    /// the sidebar as it is so it need not expand again when the window returns.
    private func update() {
        let hasModules = state.hasSidebar
        let hidden = !(state.sidebarVisible && hasModules)
        guard !state.suspended else { return }
        defer { hadModules = hasModules }
        guard sidebar.isCollapsed != hidden else { return }
        if hadModules && hasModules && view.window?.isVisible == true {
            sidebar.animator().isCollapsed = hidden
        } else {
            sidebar.isCollapsed = hidden
        }
    }

    /// Records the result of a divider drag in the window state. Skip automatic collapses when there are no modules to
    /// show, since the user did not choose them.
    private func recordCollapse() {
        guard state.hasSidebar, state.sidebarVisible == sidebar.isCollapsed else { return }
        state.sidebarVisible = !sidebar.isCollapsed
    }

    /// Handles the system sidebar button. Like the menu command, it only updates the window state.
    override func toggleSidebar(_ sender: Any?) { state.sidebarVisible.toggle() }
}

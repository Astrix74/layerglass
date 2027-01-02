// The scope selected at the top of the window includes the tool, project, and setup. Each module remembers its own
// browsing position. When the user switches modules, the outgoing module passes the scope to the next one here so the
// page changes and the scope stays the same.

/// One instance per window, shared by its modules.
@MainActor
final class WindowScope {
    /// A selection contains only IDs and names and grants no read access. The receiving module queries its own core
    /// again.
    struct Selection: Equatable {
        var tool: ToolId
        /// The project ID, or `nil` when viewing This Mac.
        var project: String?
        /// The project name. Other modules need it to display a project under temporary inspection because it isn't in
        /// their lists.
        var projectName: String?
        /// The setup to display for each tool. Tools without an entry show their first setup.
        var shown: [ShownSetup] = []
        /// The selected client ID for each tool.
        var clients: [ToolId: String] = [:]
    }

    /// The window's current scope, or `nil` until the first update. The visible module updates it when the user changes
    /// the selection or leaves the module.
    var selection: Selection? {
        didSet { if selection != oldValue { changed?() } }
    }
    /// Called when the scope changes. Configuration kinds always appear in the sidebar, so they must follow tool
    /// changes in other modules too.
    var changed: (() -> Void)?
}

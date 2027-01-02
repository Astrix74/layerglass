// The contract between the app and its modules. The window shell, system menus, and Settings window use only the
// members listed here. Each module manages its own data, access grants, and background tasks. `InstalledModules` lists
// the app's modules, starting with Configuration.
import SwiftUI

/// A sidebar row identifying a module and one of its pages. Modules tag their rows so the shell knows which module the
/// user clicked.
struct SidebarItem: Hashable {
    /// The module ID.
    let module: String
    /// The page ID defined by the module. The shell passes it back unchanged.
    let page: AnyHashable
}

/// A command the module provides to system menus, such as Configuration's "Inspect project…". It appears in the File
/// menu, the menu bar icon's menu, and the Dock menu.
@MainActor
struct ModuleCommand {
    /// The menu title. Since the menu is visible outside the window, the title omits the current project, file, and
    /// search query.
    let title: String
    /// The system symbol beside the title.
    let symbol: String
    /// The key paired with ⌘ in the File menu, or an empty string for commands without a shortcut.
    let key: String
    /// Runs the command with the window as its argument. The window is already back in front and ready to receive
    /// keyboard input.
    let perform: @MainActor (NSWindow) -> Void
}

/// A module in one window. Each window keeps its own instance until it closes. `start` creates the runtime data and
/// `stop` releases it.
@MainActor
protocol WindowModule: AnyObject {
    /// A stable English ID for the sidebar and UI tests.
    var id: String { get }
    /// The name in the sidebar.
    var title: String { get }
    /// The system symbol beside the name.
    var symbol: String { get }

    /// Whether the user has left the module enabled.
    var enabled: Bool { get }
    /// The module is enabled and its required settings have loaded, so it can start.
    var available: Bool { get }
    /// The module is running and can display content.
    var running: Bool { get }
    /// The initial read is still in progress, so window commands are unavailable.
    var loading: Bool { get }
    /// Starts the module. Does nothing if the module is already running or unavailable.
    func start()
    /// Stops the module and releases runtime data and access grants. The window keeps the user's place and any pending
    /// work.
    func stop()
    /// Tells the window to dismiss the module's search panel and folder picker when the module stops. The window sets
    /// this callback.
    var didStop: (() -> Void)? { get set }
    /// Called just before the window shows this module. On first open, the window calls this before `start`.
    func willShow()
    /// Called just before the window switches to another module. This module keeps running.
    func willLeave()
    /// Rechecks the contents on disk in case they have changed.
    func lookAgain()
    /// Masks any visible sensitive content again when the window stops receiving keyboard input.
    func hideSecrets()
    /// Waits for reads in progress to finish.
    func settle() async

    /// The window title, also shown in the system Window menu. Empty when there is no content.
    var windowTitle: String? { get }
    /// Whether the user can go back.
    var canGoBack: Bool { get }
    /// Whether the user can go forward.
    var canGoForward: Bool { get }
    /// Moves `step` places through the history. Negative values move backward.
    func move(by step: Int)
    /// Whether the user can search and switch scopes. Both actions are unavailable while the folder picker is open or
    /// the source is changing.
    var acceptsCommands: Bool { get }
    /// Whether the current page has searchable content.
    var canSearch: Bool { get }
    /// Whether the search panel is open.
    var searching: Bool { get set }

    /// The number of items awaiting the user's attention. It appears to the right of the sidebar group name when the
    /// group is collapsed.
    var badge: Int { get }
    /// Whether the sidebar group is expanded.
    var expanded: Bool { get set }
    /// The page selected in the sidebar. The binding applies only to the content running when the window obtains it.
    /// Events that arrive after the module stops have no effect.
    var selection: Binding<AnyHashable?> { get }
    /// The rows in the sidebar group, each tagged with a `SidebarItem`.
    var sidebarRows: AnyView { get }
    /// The toolbar controls between the history buttons and search.
    var toolbar: AnyView { get }
    /// Returns the content of the main area at its current width, `width`.
    func page(width: CGFloat) -> AnyView
    /// The search panel that overlays the window's content.
    var searchPanel: AnyView { get }

    /// The module's commands in the system menu. The app creates the menu once at launch, so its contents and order
    /// stay the same as modules start and stop.
    var commands: [ModuleCommand] { get }
    /// Asks the window to run one of this module's commands. The window switches to this module and returns to the
    /// foreground before running the command. The window sets this callback.
    var runCommand: ((ModuleCommand) -> Void)? { get set }
    /// The status shown in the menu bar icon's menu, such as a read in progress or the reason a read failed. Empty when
    /// there is nothing to report.
    var statusText: String? { get }
    /// The module's section in the Settings window, shown when the module is available. `show` opens the module in the
    /// most recently used window. `close` closes Settings.
    func settings(show: @escaping () -> Void, close: @escaping () -> Void) -> AnyView
}

extension WindowModule {
    // Modules that need no action when the window switches modules can omit both methods.
    func willShow() {}
    func willLeave() {}
    // Modules that use only their own search panel can search whenever they accept commands.
    var canSearch: Bool { acceptsCommands }
    var badge: Int { 0 }
}

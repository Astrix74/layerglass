// From left to right, the window's native toolbar contains the sidebar toggle, back and forward buttons, the current
// module's controls, search, and settings. The system determines the height, button sizes, glass background, and
// grouping. See https://developer.apple.com/design/human-interface-guidelines/toolbars for the design guidelines.
import AppKit
import SwiftUI

/// Each window has its own toolbar. It creates items once and updates only their content and availability as state
/// changes.
@MainActor
final class WindowToolbar: NSObject, NSToolbarDelegate {
    private let state: WindowState
    private let openSettings: () -> Void
    /// The system toolbar has a fixed layout. Users cannot add or remove buttons.
    private let toolbar = NSToolbar(identifier: "layerglass.workspace")
    /// The system groups the back and forward buttons on a single glass background.
    private let history: NSToolbarItemGroup
    /// Controls supplied by the current module. Configuration shows the scope and tool here.
    private let controls = NSToolbarItem(itemIdentifier: .controls)
    /// Hosts the module's controls. The view sizes itself to the content and truncates it to fit the available width.
    private let content: ModuleControls
    private let search = NSButton()
    /// The sidebar toggle the system creates.
    private weak var sidebar: NSToolbarItem?
    private weak var window: NSWindow?
    private weak var split: WindowSplit?

    /// Creates the items before `install` adds them to the window.
    init(state: WindowState, openSettings: @escaping () -> Void) {
        self.state = state
        self.openSettings = openSettings
        content = ModuleControls(ModuleToolbar().environment(state))
        let names = [String(localized: "Back"), String(localized: "Forward")]
        history = NSToolbarItemGroup(
            itemIdentifier: .history,
            images: zip(["chevron.backward", "chevron.forward"], names).map { Self.symbol($0, name: $1) },
            selectionMode: .momentary, labels: names, target: nil, action: #selector(move(_:)))
        super.init()
        history.target = self
        history.isNavigational = true
        // Let `update` below determine which items are enabled. Turn off automatic system validation.
        for (item, name) in zip(history.subitems, names) {
            item.autovalidates = false
            item.toolTip = name
        }
        history.autovalidates = false
        controls.view = content
        controls.visibilityPriority = .high
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = false
    }

    /// Installs the toolbar in the window and starts tracking state. `split` handles the sidebar button's action and
    /// reports the current page width to the toolbar.
    func install(in window: NSWindow, split: WindowSplit) {
        self.window = window
        self.split = split
        split.didResize = { [weak self] width, collapsed in
            // When the sidebar collapses, the window buttons and sidebar toggle move above the page.
            self?.content.room = width - Layout.toolbarReserve - (collapsed ? Layout.windowControlsWidth : 0)
        }
        window.titleVisibility = .hidden
        window.toolbarStyle = .unified
        window.toolbar = toolbar
        follow(self) { $0.update() }
    }

    /// Updates the title and buttons for the current module. Only Settings remains available when no module is running.
    private func update() {
        let module = state.current
        let searching = module.searching
        window?.title = module.windowTitle ?? String(localized: "Layerglass")
        history.isHidden = !module.running
        history.subitems[0].isEnabled = module.canGoBack && !searching
        history.subitems[1].isEnabled = module.canGoForward && !searching
        controls.isHidden = !module.running
        search.isEnabled = module.running && module.acceptsCommands && module.canSearch && !searching
        sidebar?.isEnabled = state.hasSidebar && !searching
    }

    /// Lists items from left to right. The sidebar toggle sits above the sidebar. The other items sit above the page,
    /// with search and settings on the right.
    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.toggleSidebar, .sidebarTrackingSeparator, .history, .controls, .flexibleSpace, .search, .settings]
    }

    /// The allowed items match the defaults.
    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    /// The system creates the sidebar toggle. Set its target explicitly so it works even when keyboard focus is outside
    /// the split view.
    func toolbarWillAddItem(_ notification: Notification) {
        guard let item = notification.userInfo?["item"] as? NSToolbarItem, item.itemIdentifier == .toggleSidebar
        else { return }
        sidebar = item
        item.target = split
        item.autovalidates = false
        item.view?.setAccessibilityIdentifier("sidebar:toggle")
    }

    /// Returns the items created in advance.
    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
        willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        switch identifier {
        case .history: history
        case .controls: controls
        case .search:
            item(
                .search, search, symbol: "magnifyingglass", name: String(localized: "Search"),
                hint: String(localized: "Search (⌘K)"), action: #selector(beginSearch))
        case .settings:
            item(
                .settings, NSButton(), symbol: "gearshape", name: String(localized: "Settings"),
                hint: String(localized: "Settings (⌘,)"), action: #selector(showSettings))
        default: nil
        }
    }

    /// Creates an icon button. Using a system button as the view lets UI tests and VoiceOver find it by ID.
    private func item(
        _ identifier: NSToolbarItem.Identifier, _ button: NSButton, symbol: String, name: String, hint: String,
        action: Selector
    ) -> NSToolbarItem {
        button.image = Self.symbol(symbol, name: name)
        button.bezelStyle = .toolbar
        button.target = self
        button.action = action
        button.setAccessibilityLabel(name)
        button.setAccessibilityIdentifier(identifier.rawValue)
        let item = NSToolbarItem(itemIdentifier: identifier)
        item.view = button
        item.label = name
        item.toolTip = hint
        item.visibilityPriority = .high
        item.autovalidates = false
        return item
    }

    /// Returns a system symbol with `name` as its VoiceOver label.
    private static func symbol(_ symbol: String, name: String) -> NSImage {
        NSImage(systemSymbolName: symbol, accessibilityDescription: name) ?? NSImage()
    }

    /// Moves one step forward or back.
    @objc private func move(_ sender: NSToolbarItemGroup) {
        state.current.move(by: sender.selectedIndex == 0 ? -1 : 1)
    }

    /// Opens search in the current module.
    @objc private func beginSearch() {
        guard state.current.acceptsCommands else { return }
        state.current.searching = true
    }

    /// The main menu and this button open the same Settings window.
    @objc private func showSettings() { openSettings() }
}

private extension NSToolbarItem.Identifier {
    static let history = Self("toolbar:history")
    static let controls = Self("toolbar:controls")
    static let search = Self("search:open")
    static let settings = Self("settings:open")
}

/// The current module's controls. Switching modules recreates them.
private struct ModuleToolbar: View {
    @Environment(WindowState.self) private var window

    /// Disables the controls during search so VoiceOver stays in the search panel.
    var body: some View {
        let module = window.current
        ZStack {
            if module.running { module.toolbar.id(module.id) }
        }
        .frame(maxHeight: .infinity)
        .disabled(module.searching)
        .accessibilityHidden(true, isEnabled: module.searching)
    }
}

/// The toolbar recalculates its layout only when an item's constraints change. Changes in the width of SwiftUI content
/// alone have no effect. Constrain the item to the content's ideal width, capped at the space above the page. Long
/// names truncate so buttons stay out of the overflow menu.
private final class ModuleControls: NSView {
    private let host: FittingHost
    private lazy var width = widthAnchor.constraint(equalToConstant: 0)
    /// The maximum available width, calculated from the window and sidebar widths.
    var room = Layout.pageMinWidth {
        didSet { if oldValue != room { fit() } }
    }
    private var fitPending = false

    /// `content` holds the module's controls.
    init(_ content: some View) {
        host = FittingHost(rootView: AnyView(content))
        super.init(frame: .zero)
        host.sizingOptions = [.intrinsicContentSize]
        host.translatesAutoresizingMaskIntoConstraints = false
        // The container sets both dimensions so the content cannot stretch it.
        for axis in [NSLayoutConstraint.Orientation.horizontal, .vertical] {
            host.setContentCompressionResistancePriority(.init(1), for: axis)
            host.setContentHuggingPriority(.init(1), for: axis)
        }
        addSubview(host)
        NSLayoutConstraint.activate([
            host.leadingAnchor.constraint(equalTo: leadingAnchor),
            host.trailingAnchor.constraint(equalTo: trailingAnchor),
            host.topAnchor.constraint(equalTo: topAnchor),
            host.bottomAnchor.constraint(equalTo: bottomAnchor),
            heightAnchor.constraint(equalToConstant: Layout.toolbarControlHeight),
            width,
        ])
        // When switching clients, the title and availability change in succession. Measure the final width only once
        // per layout pass.
        host.contentChanged = { [weak self] in
            guard let self, !fitPending else { return }
            fitPending = true
            Task { @MainActor [weak self] in
                guard let self else { return }
                fitPending = false
                fit()
            }
        }
        fit()
    }

    /// Instances are created only in code.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Uses the smaller of the content's ideal width and the available width.
    private func fit() {
        let wanted = min(host.intrinsicContentSize.width, max(0, room))
        if wanted >= 0, width.constant != wanted { width.constant = wanted }
    }

    /// Notifies the container when the content's ideal size changes.
    private final class FittingHost: NSHostingView<AnyView> {
        /// Signals that the ideal size may have changed.
        var contentChanged: (() -> Void)?

        override func invalidateIntrinsicContentSize() {
            super.invalidateIntrinsicContentSize()
            contentChanged?()
        }
    }
}

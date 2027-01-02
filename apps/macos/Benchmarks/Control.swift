// Standalone native window for comparison. It matches the app's window size, system toolbar, system sidebar and native
// tool picker. It builds separately with swiftc. Then profile-mac.mjs packages it with the same signing and system
// protections as the app. It shows a card or a list, links to neither the app nor Rust and never accesses
// configuration. It provides a baseline for cold launch time and for the time the system menu and sidebar themselves
// take during window interactions.
import AppKit
import SwiftUI

/// Uses the same AppKit lifecycle as the main app and runs just once in a fresh, isolated guest.
@main
@MainActor
final class Control: NSObject, NSApplicationDelegate, NSToolbarDelegate {
    /// The window owns its content and toolbar.
    private var window: NSWindow?
    /// Manages the left and right columns and receives the system's sidebar toggle action.
    private let split = NSSplitViewController()
    /// Installs the menu bar item after creating the main window, just as the app does, without linking the
    /// configuration module.
    private var status: NSStatusItem?

    /// Keeps only the state needed to switch tools and kinds.
    @Observable final class Selection {
        /// The selected tool's index in the picker.
        var tool = 0
        /// The row index of the selected kind in the sidebar.
        var kind: Int? = 0
    }

    /// The selection shared by the toolbar, sidebar and content.
    private let selection = Selection()

    /// Starts the standard AppKit event loop.
    static func main() {
        let controller = Control()
        let app = NSApplication.shared
        app.delegate = controller
        app.setActivationPolicy(.regular)
        withExtendedLifetime(controller) { app.run() }
    }

    /// Schedules work on the main queue just as the production window does.
    func applicationDidFinishLaunching(_ notification: Notification) {
        DispatchQueue.main.async { self.show() }
    }

    /// Uses the size and position supplied by the timer. The actual window size is checked independently after launch
    /// timing ends.
    private func show() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
            styleMask: [.titled, .closable, .resizable, .miniaturizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        self.window = window
        window.isReleasedWhenClosed = false
        window.titleVisibility = .hidden
        window.title = "Claude Code"
        let sidebar = NSSplitViewItem(sidebarWithViewController: column(ReferenceSidebar(state: selection)))
        sidebar.minimumThickness = 220
        sidebar.maximumThickness = 340
        split.addSplitViewItem(sidebar)
        split.addSplitViewItem(NSSplitViewItem(viewController: column(ReferencePage(state: selection))))
        window.contentViewController = split
        window.contentMinSize = NSSize(width: 900, height: 572)
        let toolbar = NSToolbar(identifier: "layerglass.control")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        window.toolbarStyle = .unified
        window.toolbar = toolbar
        window.setFrame(NSRect(x: 0, y: 0, width: 1280, height: 800), display: false)
        window.center()
        window.setFrameAutosaveName("main")
        window.setFrameUsingName("main", force: true)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        // As in the main app, install the menu bar icon after drawing the first screen.
        let drawn = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, false, .max) { _, _ in
            MainActor.assumeIsolated { self.installStatus() }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), drawn, .commonModes)
    }

    /// Schedules the main window and system menu bar separately, as the main app does, and includes the cost of
    /// building the menu.
    private func installStatus() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = NSImage(systemSymbolName: "square.3.layers.3d", accessibilityDescription: "Control")
        item.menu = NSHostingMenu(
            rootView: Group {
                Button("Show Control") { [weak self] in self?.window?.makeKeyAndOrderFront(nil) }
                Divider()
                Button("Quit Control") { NSApp.terminate(nil) }
            })
        status = item
    }

    /// Wraps a column's content in the view controller the system split view requires.
    private func column(_ view: some View) -> NSViewController {
        let controller = NSViewController()
        let host = NSHostingView(rootView: view)
        host.sizingOptions = []
        controller.view = host
        return controller
    }

    /// Returns the same left-to-right order as the app's toolbar.
    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [
            .toggleSidebar, .sidebarTrackingSeparator, .init("history"), .init("tools"), .flexibleSpace,
            .init("search"), .init("settings"),
        ]
    }

    /// Allows exactly the default items.
    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    /// Creates each item by identifier. The buttons do nothing. Only the tool picker changes the content.
    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
        willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        let symbol = { NSImage(systemSymbolName: $0, accessibilityDescription: $1) ?? NSImage() }
        switch identifier.rawValue {
        case "history":
            let group = NSToolbarItemGroup(
                itemIdentifier: identifier,
                images: [symbol("chevron.backward", "Back"), symbol("chevron.forward", "Forward")],
                selectionMode: .momentary, labels: ["Back", "Forward"], target: nil, action: nil)
            group.isNavigational = true
            return group
        case "tools":
            let item = NSToolbarItem(itemIdentifier: identifier)
            item.view = NSHostingView(rootView: ReferenceTools(state: selection))
            return item
        case "search", "settings":
            let item = NSToolbarItem(itemIdentifier: identifier)
            let button = NSButton()
            button.image = symbol(identifier.rawValue == "search" ? "magnifyingglass" : "gearshape", identifier.rawValue)
            button.bezelStyle = .toolbar
            item.view = button
            return item
        default: return nil
        }
    }
}

/// Provides controls solely to compare native window setup and time to first interaction under equivalent conditions.
/// Switching tools updates a static Overview page.
private struct ReferenceTools: View {
    /// The selected tool.
    @Bindable var state: Control.Selection

    /// Places the scope button next to the tool picker and matches the app's toolbar styling.
    var body: some View {
        HStack(spacing: 0) {
            Button("This Mac", systemImage: "desktopcomputer") {}.labelStyle(.titleAndIcon)
            Image(systemName: "chevron.forward").foregroundStyle(.tertiary).accessibilityHidden(true)
            Picker("Tool", selection: $state.tool) {
                Text("Claude Code").tag(0)
                Text("Codex").tag(1)
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .accessibilityIdentifier("toolbar:tools")
        }
        .buttonStyle(.accessoryBar)
        .controlSize(.extraLarge)
        .fixedSize()
    }
}

/// Preserves native sidebar selection behavior with just one collapsible group and three rows. The identifiers match
/// the app's sidebar so the timer can use the same click actions.
private struct ReferenceSidebar: View {
    /// The selected row.
    @Bindable var state: Control.Selection
    /// Whether the group is expanded.
    @State private var expanded = true

    /// The native sidebar list.
    var body: some View {
        List(selection: $state.kind) {
            DisclosureGroup(isExpanded: $expanded) {
                Label("Overview", systemImage: "square.grid.2x2").tag(0).accessibilityIdentifier("kind:summary")
                Label("MCP", systemImage: "puzzlepiece").tag(1).accessibilityIdentifier("kind:mcp")
                Label("Skills", systemImage: "sparkles").tag(2).accessibilityIdentifier("kind:skills")
            } label: {
                Button {
                    expanded.toggle()
                } label: {
                    Label {
                        Text("Configuration").fontWeight(.semibold)
                    } icon: {
                        Image(systemName: "slider.horizontal.3").foregroundStyle(.tint)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .listStyle(.sidebar)
    }
}

/// Shows a card with the current selection or a column of buttons. Doesn't simulate scans, searches or diagnostics.
private struct ReferencePage: View {
    /// The selected tool and kind.
    let state: Control.Selection

    /// Uses a native scroll view just like the app. The color swatch matches the size of the app's tool logo so the
    /// timer can tell when the new content has been drawn.
    var body: some View {
        let listing = state.kind == 1
        let first = state.tool == 0
        ScrollView {
            if state.kind == 2 {
                ReferenceList()
            } else {
                HStack(spacing: 12) {
                    RoundedRectangle(cornerRadius: 10)
                        .fill(listing ? Color.blue : first ? Color.orange : Color.black)
                        .frame(width: 44, height: 44)
                    Text(listing ? "trial" : first ? "Claude Code" : "Codex").font(.largeTitle)
                    Spacer()
                }
                .padding(14)
                .background(.background, in: RoundedRectangle(cornerRadius: 16))
                .padding(24)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier(listing ? "row:trial" : first ? "overview:claudeCode" : "overview:codex")
            }
        }
        .frame(maxWidth: .infinity)
    }
}

/// A column of buttons for comparing scrolling performance. It has as many rows as the app's Skills list, with two
/// pieces of text per row.
private struct ReferenceList: View {
    var body: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(1...250, id: \.self) { number in
                Button {
                } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 12) {
                        Text(verbatim: "sample-\(number)").frame(width: 180, alignment: .leading)
                        Text(verbatim: "Sample \(number)").foregroundStyle(.secondary)
                        Spacer()
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("row:sample-\(number)")
            }
        }
        .background(.background, in: RoundedRectangle(cornerRadius: 16))
        .padding(24)
    }
}

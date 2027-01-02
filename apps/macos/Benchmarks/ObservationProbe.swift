// The external driver includes this probe for --objects and --compile. In probe mode it measures system objects and
// view state as SwiftUI updates or replaces rows. The probe never launches Layerglass or links the configuration core.
// All labels use fixed text. Heap sampling never reads the content.
import AppKit
import SwiftUI

/// Compares recreation with in-place updates in a separate process for each container, keeping dimensions and display
/// timing the same.
@MainActor enum ObservationProbe {
    /// Each item's lifetime follows the state slot in its SwiftUI view.
    private final class Token {}

    /// Keeps only weak references so observation itself doesn't extend the lifetime of control state.
    private final class Registry {
        let items = NSHashTable<Token>.weakObjects()
        var appearances = 0
    }

    /// After comparing reuse with replacement, uses the same buttons to check scrolling, split views, lists and nested
    /// native hosts separately.
    private enum Mode: String {
        case text, selection, button, reuse
        case scroll, split, toolbar, retained
        case emptySidebar, parallelList, horizontal, hosted
        case windowToolbar, titleAccessory
        /// A window with a sidebar and a button at the right end of the toolbar. The scroll view alternates between
        /// filling the width and leaving room on the right, so the button is sometimes above it and sometimes outside
        /// it.
        case toolbarEdge

        /// These groups keep the buttons in place and change only their titles or width. The others remove and remount
        /// them.
        var preservesRows: Bool { [.reuse, .retained, .toolbarEdge].contains(self) }
    }

    /// Matches the app's toolbar layout with a sidebar toggle, a sidebar separator and a system button at the right
    /// end.
    private final class TrailingButton: NSObject, NSToolbarDelegate {
        /// The button's ID.
        private static let sample = NSToolbarItem.Identifier("Sample")

        /// Uses flexible space to push the button to the right end.
        func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            [.toggleSidebar, .sidebarTrackingSeparator, .flexibleSpace, Self.sample]
        }

        /// Allows exactly the default items.
        func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
            toolbarDefaultItemIdentifiers(toolbar)
        }

        /// Uses a system button as the view, just like Search and Settings in the app's toolbar.
        func toolbar(
            _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier,
            willBeInsertedIntoToolbar flag: Bool
        ) -> NSToolbarItem? {
            let button = NSButton(title: "Sample", target: nil, action: nil)
            button.bezelStyle = .toolbar
            let item = NSToolbarItem(itemIdentifier: identifier)
            item.view = button
            return item
        }
    }

    /// Hosts different content in the same container. Weak references show how many state tokens remain alive after
    /// each group of updates.
    private struct Rows: View {
        let registry: Registry
        let mode: Mode
        let active: Bool
        @State private var token = Token()

        var body: some View {
            VStack {
                ForEach(0..<6, id: \.self) { index in
                    let label = active ? "Item \(index)" : "Line \(index)"
                    switch mode {
                    case .text: Text(label)
                    case .selection: Text(label).textSelection(.enabled)
                    case .button, .reuse, .scroll, .split, .toolbar, .retained,
                        .emptySidebar, .parallelList, .horizontal, .hosted, .windowToolbar, .titleAccessory, .toolbarEdge:
                        Button(label) {}.buttonStyle(.plain)
                    }
                }
            }
            .onAppear {
                registry.items.add(token)
                registry.appearances += 1
            }
        }
    }

    /// Provides a comparison for the nested workspace. Tests only the hosting boundary without replacing the actual
    /// window or retaining old pages.
    private struct Hosted<Content: View>: NSViewRepresentable {
        let content: Content

        func makeNSView(context: Context) -> NSHostingView<Content> {
            NSHostingView(rootView: content)
        }

        func updateNSView(_ view: NSHostingView<Content>, context: Context) {
            view.rootView = content
        }
    }

    /// Modes that preserve rows update six titles in place. The other modes insert and remove six rows at the same
    /// location.
    private struct Screen: View {
        let mode: Mode
        let active: Bool
        let registry: Registry

        var body: some View {
            switch mode {
            case .scroll, .windowToolbar, .titleAccessory: ScrollView { content }
            case .toolbarEdge:
                HStack(spacing: 0) {
                    ScrollView { content }.frame(maxWidth: active ? 480 : .infinity)
                    if active { Color.clear }
                }
            case .parallelList:
                HStack {
                    sidebar
                    ScrollView { content }
                }
            case .horizontal:
                HSplitView {
                    sidebar
                    ScrollView { content }
                }
            case .split, .toolbar, .retained, .emptySidebar, .hosted:
                NavigationSplitView {
                    if mode == .emptySidebar { Text("One") } else { sidebar }
                } detail: {
                    if mode == .hosted {
                        Hosted(content: ScrollView { content })
                    } else {
                        ScrollView { content }
                            .toolbar {
                                if mode == .toolbar || mode == .retained { ToolbarItem { Button("Sample") {} } }
                            }
                    }
                }
            default: content
            }
        }

        /// The same static list paired in turn with a navigation split view, a native horizontal split view and a plain
        /// container.
        private var sidebar: some View {
            List {
                Text("One")
                Text("Two")
            }.frame(minWidth: 200, maxWidth: 260)
        }

        /// Keeps the same layout for all six rows. Inactive groups show Idle unless they preserve rows.
        private var content: some View {
            VStack {
                if active || mode.preservesRows { Rows(registry: registry, mode: mode, active: active) } else { Text("Idle") }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// Waits for the display to update. When `handlingEvents` is true, also processes app events so activation requests
    /// take effect.
    private static func wait(_ seconds: TimeInterval, handlingEvents: Bool) {
        let end = Date(timeIntervalSinceNow: seconds)
        guard handlingEvents else { return RunLoop.current.run(until: end) }
        while end.timeIntervalSinceNow > 0 {
            if let event = NSApp.nextEvent(matching: .any, until: end, inMode: .default, dequeue: true) { NSApp.sendEvent(event) }
        }
    }

    /// Runs only from the Profile entry point after it verifies the temporary directory and virtual machine marker.
    /// Keeps timing separate from app interaction.
    static func run() throws {
        guard CommandLine.arguments.count == 3, let mode = Mode(rawValue: CommandLine.arguments[2])
        else { throw Check("reference mode") }
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        let window = NSWindow(
            contentRect: NSRect(x: 160, y: 120, width: 960, height: 640),
            // The system adjusts the button's glass to the scroll view beneath it only when content extends under the
            // toolbar.
            styleMask: mode == .toolbarEdge ? [.titled, .closable, .fullSizeContentView] : [.titled, .closable],
            backing: .buffered, defer: false)
        app.finishLaunching()
        let registry = Registry()
        let host = NSHostingView(rootView: Screen(mode: mode, active: false, registry: registry))
        // These groups use the same ScrollView. Vary only the container for commands at the top of the window to rule
        // out effects from the sidebar and tool switching.
        let trailing = TrailingButton()
        if mode == .windowToolbar {
            window.toolbar = NSToolbar(identifier: "Commands")
        } else if mode == .titleAccessory {
            let commands = NSTitlebarAccessoryViewController()
            commands.layoutAttribute = .bottom
            commands.view = NSButton(title: "Sample", target: nil, action: nil)
            window.addTitlebarAccessoryViewController(commands)
        }
        if mode == .toolbarEdge {
            host.sizingOptions = []
            let split = NSSplitViewController()
            for (view, sidebar) in [(NSView(), true), (host, false)] {
                let controller = NSViewController()
                controller.view = view
                split.addSplitViewItem(
                    sidebar ? NSSplitViewItem(sidebarWithViewController: controller) : NSSplitViewItem(viewController: controller))
            }
            window.contentViewController = split
            window.setContentSize(NSSize(width: 960, height: 640))
            // As in the app, install the split view before the toolbar and show only the button icon.
            let toolbar = NSToolbar(identifier: "Edge")
            toolbar.delegate = trailing
            toolbar.displayMode = .iconOnly
            window.toolbarStyle = .unified
            window.toolbar = toolbar
        } else {
            window.contentView = host
        }
        window.makeKeyAndOrderFront(nil)
        // Keep this window active as in the long app test. The other groups don't check activation.
        if mode == .toolbarEdge { app.activate(ignoringOtherApps: true) } else { app.activate() }
        wait(0.6, handlingEvents: mode == .toolbarEdge)
        if mode == .toolbarEdge { guard app.isActive, window.isKeyWindow else { throw Check("reference window inactive") } }
        for round in 0...60 {
            for active in [true, false] {
                autoreleasepool {
                    host.rootView = Screen(mode: mode, active: active, registry: registry)
                    wait(0.15, handlingEvents: mode == .toolbarEdge)
                }
            }
            guard round.isMultiple(of: 20) else { continue }
            // The comparison is invalid if the controls never mount or the reuse group recreates them repeatedly.
            guard registry.appearances == (mode.preservesRows ? 1 : round + 1) else { throw Check("reference rows") }
            let counts = try liveCounts(getpid())
            print(
                "reference", mode.rawValue, round, registry.appearances, registry.items.allObjects.count,
                counts[0], counts[1], counts[4])
            fflush(stdout)
        }
        window.contentView = nil
        window.orderOut(nil)
    }
}

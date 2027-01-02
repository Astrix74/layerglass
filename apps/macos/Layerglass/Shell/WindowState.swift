// Tracks the installed modules, current module, and sidebar visibility for one window or native tab. All requests to
// start and stop modules originate here.
import Observation
import SwiftUI

/// Stops all modules when the window is hidden, minimized, or closed. When the window returns, it restarts only the
/// modules previously opened in that window.
@Observable @MainActor
final class WindowState {
    /// The sidebar lists modules in this order.
    let modules: [any WindowModule]
    /// The module on display. The toolbar, main area, and search all follow it.
    private(set) var current: any WindowModule
    /// Sidebar visibility applies only to this window.
    var sidebarVisible = true
    /// Whether the window is hidden, minimized, or closed.
    private(set) var suspended = false
    /// The IDs of modules opened in this window. Unopened modules stay stopped, so they never read their data.
    @ObservationIgnored private var opened: Set<String>
    /// The window dismisses the search panel and folder picker when a module stops or the window switches modules.
    @ObservationIgnored var didLeaveModule: (() -> Void)?

    /// A new window shows the first module. `modules` must contain at least one module.
    init(modules: [any WindowModule]) {
        self.modules = modules
        current = modules[0]
        opened = [modules[0].id]
        for module in modules {
            module.didStop = { [weak self] in self?.didLeaveModule?() }
        }
        current.willShow()
    }

    /// The sidebar can appear only when at least one module is running.
    var hasSidebar: Bool { modules.contains { $0.running } }

    /// Called when a module's enabled state or settings change. Hidden windows stay suspended. Switch to the first
    /// enabled module only if the current one is disabled. Keep the current module selected while its settings load, or
    /// the window would land on a different module at every launch.
    func reconcile() {
        if !current.enabled, let next = modules.first(where: { $0.enabled }) { show(next) }
        for module in modules {
            if module.available && !suspended && opened.contains(module.id) { module.start() } else { module.stop() }
        }
    }

    /// Stops all modules. Repeated calls have no effect.
    func suspend() {
        guard !suspended else { return }
        suspended = true
        reconcile()
    }

    /// Restarts previously opened modules. The system may send several resume notifications. Only the first takes
    /// effect.
    func resume() {
        guard suspended else { return }
        suspended = false
        reconcile()
    }

    /// Asks running modules to recheck the contents on disk.
    func lookAgain() {
        for module in modules where module.running { module.lookAgain() }
    }

    /// Switches to `module` and starts it the first time it opens. Unavailable modules cannot open.
    func open(_ module: any WindowModule) {
        guard module.available, modules.contains(where: { $0 === module }) else { return }
        show(module)
        if !suspended { module.start() }
    }

    /// Closes the current module's search panel before switching modules.
    private func show(_ module: any WindowModule) {
        opened.insert(module.id)
        guard module !== current else { return }
        current.searching = false
        current.willLeave()
        module.willShow()
        current = module
        didLeaveModule?()
    }

    /// The selected sidebar row. If the row belongs to another module, the window switches to that module before
    /// passing it the selection.
    var selection: Binding<SidebarItem?> {
        let shown = current
        let page = shown.selection
        return Binding {
            page.wrappedValue.map { SidebarItem(module: shown.id, page: $0) }
        } set: { [weak self] item in
            guard let self, let item else { return }
            if item.module == shown.id {
                page.wrappedValue = item.page
            } else if let next = modules.first(where: { $0.id == item.module }) {
                open(next)
                next.selection.wrappedValue = item.page
            }
        }
    }
}

/// Runs `update` immediately and again whenever any state it reads changes. Stops when `owner` is released. AppKit
/// controls lack SwiftUI's automatic state tracking, so the toolbar and split view use this to update themselves.
@MainActor
func follow<Owner: AnyObject & Sendable>(_ owner: Owner, _ update: @escaping @MainActor (Owner) -> Void) {
    withObservationTracking {
        update(owner)
    } onChange: { [weak owner] in
        // The notification arrives before the state changes. Wait until the next turn of the run loop to read the new
        // value.
        Task { @MainActor in
            if let owner { follow(owner, update) }
        }
    }
}

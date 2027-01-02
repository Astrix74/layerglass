// AppKit manages the File and Dock menus. SwiftUI draws the menu for the menu bar icon. All three list the same module
// commands.
import SwiftUI

/// Identifies the module and command index for a menu item. Menus outlive windows, so the item stores only these
/// identifiers and retrieves the command from the most recently used window at execution time.
struct ModuleCommandReference {
    /// The module ID.
    let module: String
    /// The command's index in the fixed order of the module's `commands`.
    let index: Int
}

extension LayerglassApp {
    /// Adds the commands from `module` to `menu` in order. The Dock menu doesn't support shortcuts, so callers pass
    /// `false` for `keys`.
    func addCommands(of module: any WindowModule, to menu: NSMenu, keys: Bool) {
        for (index, command) in module.commands.enumerated() {
            let item = menu.addItem(
                withTitle: command.title, action: #selector(runModuleCommand(_:)), keyEquivalent: keys ? command.key : "")
            item.representedObject = ModuleCommandReference(module: module.id, index: index)
            item.target = self
        }
    }

    /// Returns the menu item's module and command from the most recently used window.
    func moduleCommand(for item: NSMenuItem) -> (module: any WindowModule, command: ModuleCommand)? {
        guard let reference = item.representedObject as? ModuleCommandReference,
            let module = windows.current.state.modules.first(where: { $0.id == reference.module }),
            module.commands.indices.contains(reference.index)
        else { return nil }
        return (module, module.commands[reference.index])
    }

    /// Returns a module in the View menu from the most recently used window.
    func module(for item: NSMenuItem) -> (any WindowModule)? {
        windows.current.state.modules.first { $0.id == item.representedObject as? String }
    }

    /// Switches to a module and expands its sidebar group. Arrow keys can't select sidebar group headings, so this
    /// command lets keyboard users switch modules.
    @objc func openModule(_ sender: NSMenuItem) {
        guard validateMenuItem(sender), let module = module(for: sender) else { return }
        windows.current.state.open(module)
        module.expanded = true
    }

    /// Sends module commands from the File and Dock menus to the most recently used window.
    @objc func runModuleCommand(_ sender: NSMenuItem) {
        guard let (module, command) = moduleCommand(for: sender) else { return }
        windows.current.run(command, of: module)
    }
}

/// The menu bar icon's menu shows the current module's status, search and each module's own commands.
struct ModuleCommands: View {
    /// Gets the most recently used window each time the menu opens without keeping state from the previous tab.
    let windows: WorkspaceWindows

    /// Shows commands as unavailable while loading or while a picker is open. Omits commands for modules that are off.
    var body: some View {
        let window = windows.current
        let current = window.state.current
        if current.available {
            if let status = current.statusText { Text(verbatim: status) }
            Button(String(localized: "Search"), systemImage: "magnifyingglass") { window.searchWorkspace() }
                .disabled(!current.acceptsCommands || !current.canSearch)
        }
        ForEach(window.state.modules.filter(\.available), id: \.id) { module in
            ForEach(Array(module.commands.enumerated()), id: \.offset) { _, command in
                Button(command.title, systemImage: command.symbol) { window.run(command, of: module) }
                    .disabled(!module.acceptsCommands)
            }
        }
    }
}

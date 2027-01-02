// The sidebar lists groups for each module, and the main area shows the current module's page. `WindowSplit` lays out
// the two columns.
import SwiftUI

/// The main area passes its width only to the page. Resizing leaves the window state unchanged.
struct WindowView<Fallback: View>: View {
    @Environment(WindowState.self) private var window
    /// The search panel is a native sibling view of the page, so changing focus does not reattach the editor to the
    /// window.
    let presentSearch: (Bool) -> Void
    /// Content the app supplies when the current module is not running.
    @ViewBuilder let fallback: Fallback

    /// Keeps VoiceOver and keyboard focus out of the content behind the search panel while it is open.
    var body: some View {
        let module = window.current
        GeometryReader { area in
            ZStack {
                if module.running {
                    module.page(width: area.size.width).id(module.id)
                } else {
                    fallback
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        // Disable the modifier entirely when the content is visible. Using `accessibilityHidden(false)` would expose
        // obscured scroll areas inside it to VoiceOver again.
        .accessibilityHidden(true, isEnabled: module.searching)
        .onChange(of: module.searching) { _, visible in presentSearch(visible) }
    }
}

/// The sidebar has one collapsible group per module. Each module supplies its own rows.
struct ModuleSidebar: View {
    @Environment(WindowState.self) private var window

    /// Lists only available modules. A module that has never opened shows only its title and starts reading data when
    /// the user opens it.
    var body: some View {
        List(selection: window.selection) {
            ForEach(window.modules.indices, id: \.self) { index in
                let module = window.modules[index]
                if module.available { ModuleGroup(module: module, open: window.open) }
            }
        }
        .listStyle(.sidebar)
        .accessibilityHidden(true, isEnabled: window.current.searching)
    }
}

/// One module's sidebar group.
private struct ModuleGroup: View {
    /// The module this group represents.
    let module: any WindowModule
    /// Opens a module that is not running yet.
    let open: (any WindowModule) -> Void

    /// Hide the group count when the group expands because each row shows its own count.
    private var badge: Int { module.running && module.expanded ? 0 : module.badge }

    /// The native outline handles the disclosure triangle, keyboard navigation, and indentation of child rows. Clicking
    /// the module title also toggles the group without adding a history entry.
    var body: some View {
        DisclosureGroup(
            isExpanded: Binding {
                module.running && module.expanded
            } set: { expanded in
                if module.running { module.expanded = expanded } else { open(module) }
            }
        ) {
            module.sidebarRows
        } label: {
            Button {
                if module.running { module.expanded.toggle() } else { open(module) }
            } label: {
                HStack {
                    Label {
                        Text(verbatim: module.title).fontWeight(.semibold)
                    } icon: {
                        Image(systemName: module.symbol).foregroundStyle(Color.accentText)
                    }
                    Spacer(minLength: Layout.tightSpacing)
                    if badge > 0 { Text(badge, format: .number).font(.callout.monospacedDigit()) }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(verbatim: module.title))
            .accessibilityValue(Text(verbatim: badge > 0 ? badge.formatted() : ""))
            .accessibilityIdentifier("module:\(module.id)")
        }
    }
}

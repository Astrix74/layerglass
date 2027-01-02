// Configuration and Sessions use the same menu items to switch setup directories.
import SwiftUI

/// Lists each directory's location and how it was found. Selecting the current item leaves the selection unchanged.
struct SetupChoices: View {
    let tool: Tool
    let setup: Setup
    let choose: (String) -> Void

    var body: some View {
        ForEach(tool.setups, id: \.id) { item in
            Toggle(isOn: selection(item)) {
                Text(verbatim: tool.status.location(of: item))
                Text(verbatim: item.how.label)
            }
        }
    }

    /// Notifies the page to switch only when the user checks a different directory.
    private func selection(_ item: Setup) -> Binding<Bool> {
        Binding(
            get: { item.id == setup.id },
            set: { if $0 && item.id != setup.id { choose(item.id) } })
    }
}

extension View {
    /// Styles the setup menu with the current directory on the button. On macOS 26, VoiceOver's "Press" action can't
    /// open the menu with a `.plain` button.
    func setupMenu() -> some View {
        menuStyle(.button).buttonStyle(.borderless).controlSize(.small)
    }
}

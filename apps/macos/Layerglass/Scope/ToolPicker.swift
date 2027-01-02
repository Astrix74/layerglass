// The tool picker follows the scope in the toolbar. An arrow connects them to form a path.
import SwiftUI

/// A system drop-down menu. Reuses the same pop-up button as tools come and go or the window narrows so keyboard focus
/// stays put.
struct ToolPicker: View {
    /// Tools available in the current scope. The picker stays hidden if there are none.
    let tools: [ToolId]
    /// The current tool.
    let selected: ToolId?
    /// Switches to another tool.
    let choose: (ToolId) -> Void

    /// Updates the options and the displayed data together.
    var body: some View {
        if !tools.isEmpty {
            HStack(spacing: 0) {
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.medium)).foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                Picker(
                    "Tool",
                    selection: Binding(
                        get: { selected?.name ?? tools.first?.name ?? "" },
                        set: { value in
                            if let tool = tools.first(where: { $0.name == value }) { choose(tool) }
                        }
                    )
                ) {
                    ForEach(tools, id: \.self) { tool in
                        Text(verbatim: tool.name).tag(tool.name).accessibilityIdentifier("tool:\(tool)")
                    }
                }
                .scopeMenu(showing: selected?.name ?? tools.first?.name ?? "")
                .accessibilityIdentifier("toolbar:tools")
            }
        }
    }
}

extension Picker {
    /// A toolbar menu with `name` on the button. The system pop-up button starts switching content while the menu fades
    /// out. `Menu` waits until it closes completely. By default, the system reserves space for the longest option. Here
    /// the button fits just the current name and arrow, while the open menu still fits the longest name.
    func scopeMenu(showing name: String) -> some View {
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize(for: .large))
        let text = ceil((name as NSString).size(withAttributes: [.font: font]).width)
        return labelsHidden().pickerStyle(.menu).frame(width: text + Layout.toolMenuChrome)
    }
}

extension View {
    /// Styles the scope and tool controls in the toolbar. The group already sits on the toolbar's glass, so individual
    /// controls show a background only on hover.
    func scopeControls() -> some View {
        // Only the scope button appears until the tool list loads. Without an explicit container, macOS 26 keeps
        // assigning the whole group's area to that button, so VoiceOver and other accessibility features still find the
        // scope button over the tool menu.
        accessibilityElement(children: .contain)
            .buttonStyle(.accessoryBar)
            .controlSize(.extraLarge)
            // The drop-down arrow sits closer to the right edge than the icon does to the left. Add a little padding to
            // balance the two sides.
            .padding(.trailing, Layout.tightSpacing)
    }
}

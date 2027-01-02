// Connects Configuration's detail and positioning state to the workspace. Only this layer needs to know both PanelView
// and the workspace layout.

import SwiftUI

/// The main page and configuration details share a window model and keep the same viewport as content changes.
struct ConfigurationArea<Page: View>: View {
    /// The space the main window provides for this layout pass.
    let room: CGFloat
    @ViewBuilder let page: Page
    /// Configuration owns the detail column's open state, browsing history and sensitive content.
    @Environment(ConfigurationModel.self) private var model: ConfigurationModel?

    /// Uses the final width immediately when locating search results and tells the detail column's Restore button when
    /// the window is narrow.
    var body: some View {
        let squeezed = Binding(
            get: { model?.panelSqueezed ?? false },
            set: { value in model?.panelSqueezed = value })
        MainAreaView(
            room: room, open: model?.panel.isOpen == true, filled: model?.panel.filled == true,
            immediate: model?.reveal != nil, keepsEmptyViewport: true, squeezed: squeezed
        ) {
            page
        } detail: { layout in
            if let model {
                PanelView(layout: layout).environment(model)
            }
        }
    }
}

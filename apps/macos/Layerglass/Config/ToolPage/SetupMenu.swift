// The tool page lists setup folders and how Layerglass found them. Both the menu and the empty list let users add a
// folder with the system picker.
import SwiftUI

/// The header menu lets users switch setups or add a folder.
struct SetupMenu: View {
    let tool: Tool
    let setup: Setup
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        let location = "\(tool.status.location(of: setup)) · \(setup.how.label)"
        SetupFolderPicker { addFolder in
            Menu {
                Section(String(localized: "\(tool.id.name) setups on this Mac")) {
                    SetupChoices(tool: tool, setup: setup) { model.show($0, of: tool.id) }
                }
                Divider()
                Button(action: addFolder) {
                    Text("Add Folder…")
                    Text("For a setup Layerglass didn't find, such as one another app keeps")
                }
            } label: {
                Text(verbatim: location).lineLimit(1).truncationMode(.middle)
            }
            .setupMenu()
            .help(Text(verbatim: location))
            .accessibilityIdentifier("setup:menu")
        }
    }
}

/// Shows an Add button directly on the page when no setup was found.
struct AddSetupRow: View {
    var body: some View {
        SetupFolderPicker { addFolder in
            HStack {
                Text("If the configuration is in another folder, add that folder.")
                    .foregroundStyle(.supportingText)
                Spacer()
                Button("Add Folder…", action: addFolder).accessibilityIdentifier("setup:add")
            }
        }
    }
}

/// Both entry points share a picker and error alerts. The alerts live outside the menu so they can appear after it
/// closes.
private struct SetupFolderPicker<Content: View>: View {
    @ViewBuilder let content: (@escaping () -> Void) -> Content
    @Environment(ConfigurationModel.self) private var model
    @State private var problem: String?

    var body: some View {
        content(addFolder)
            .alert(problem ?? "", isPresented: Binding(get: { problem != nil }, set: { if !$0 { problem = nil } })) {}
    }

    /// Passes the selected folder to the core for validation. Keeps the original setup if the user cancels.
    private func addFolder() {
        guard let path = FolderPanel.choose() else { return }
        Task { problem = await model.addFolder(at: path) }
    }
}

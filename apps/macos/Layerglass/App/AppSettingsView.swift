// App settings manage language, appearance and the system menu bar item. Modules add their own settings sections
// through a view builder.

import SwiftUI

/// The settings form accepts only app preferences and content supplied by modules.
struct AppSettingsView<Sections: View>: View {
    @Binding var showInMenuBar: Bool
    @Binding var appearance: Appearance
    /// Reopening the app to switch languages must wait until the latest changes to app preferences finish saving.
    let preferences: WindowPreferences
    /// The height of all settings after layout. The window grows or shrinks to fit.
    let resize: (CGFloat) -> Void
    /// Each module handles its own input, validation and errors.
    @ViewBuilder let sections: () -> Sections
    /// The selected interface language. Opening Settings reads the system's saved choice for this app.
    @State private var language = AppLanguage.chosen
    /// Allows only one relaunch at a time so repeated clicks can't start multiple app processes.
    @State private var reopening = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var menuIconChange = false

    var body: some View {
        Form {
            Section {
                Picker("Language", selection: $language) {
                    Text("Follow system").tag(AppLanguage.system)
                    // Show each language in its own script so people can recognize it in any interface language.
                    Text(verbatim: "简体中文").tag(AppLanguage.chinese)
                    Text(verbatim: "English").tag(AppLanguage.english)
                }
                .onChange(of: language) { language.choose() }
                // If the selected language differs from the current interface language, it hasn't taken effect yet.
                // Explain why and offer a button to apply it immediately.
                if language.waitsForReopen {
                    HStack {
                        Text("Layerglass switches language when it reopens.")
                            .foregroundStyle(.supportingText)
                        Spacer()
                        Button("Reopen Now", action: reopen)
                            .accessibilityIdentifier("settings:reopen")
                    }
                    .transition(Motion.rowInOut)
                }
                Picker("Appearance", selection: $appearance) {
                    Text("Follow system").tag(Appearance.system)
                    Text("Light").tag(Appearance.light)
                    Text("Dark").tag(Appearance.dark)
                }
                .disabled(preferences.value == nil)
                Toggle(isOn: $showInMenuBar) {
                    Label {
                        Text("Show Layerglass in the menu bar")
                    } icon: {
                        Image(systemName: "square.3.layers.3d")
                            .symbolEffect(.bounce, value: menuIconChange)
                    }
                }
                .onChange(of: showInMenuBar) { if !reduceMotion { menuIconChange.toggle() } }
                .accessibilityIdentifier("settings:menuBar")
            }
            sections()
        }
        .animation(reduceMotion ? nil : Motion.move, value: language.waitsForReopen)
        .disabled(reopening)
        .formStyle(.grouped)
        .pickerStyle(.segmented)
        // Exclude the content insets. On macOS 26, they include or exclude the title bar depending on window height.
        // Resizing the window to follow them would create an endless loop.
        .onScrollGeometryChange(for: CGFloat.self) { form in
            form.contentSize.height
        } action: { _, height in
            resize(height)
        }
    }

    /// Waits for preferences to finish saving before reopening. Keeps the current app running if saving fails.
    private func reopen() {
        guard !reopening else { return }
        reopening = true
        Task {
            guard await preferences.flush() else {
                reopening = false
                return
            }
            AppLanguage.reopen { reopening = false }
        }
    }
}

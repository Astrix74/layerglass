// The Settings window has a switch for each module. Enabled modules also show their own settings sections.
import SwiftUI

/// Switches apply to all windows. Each module's settings section follows the most recently used window.
struct ModuleSettings: View {
    /// Provides the most recently used window and shared preferences.
    let windows: WorkspaceWindows
    /// Closes the Settings window.
    let close: () -> Void

    /// Shows a warning first if preferences haven't loaded or couldn't be saved.
    var body: some View {
        let settings = windows.settings
        let window = windows.current
        if settings.failed { PreferenceWarning(settings: settings) }
        Section("Modules") {
            ForEach(window.state.modules, id: \.id) { module in
                Toggle(
                    isOn: Binding {
                        settings.isEnabled(module.id)
                    } set: {
                        settings.setEnabled($0, for: module.id)
                    }
                ) {
                    Text(verbatim: module.title)
                }
                .accessibilityIdentifier("settings:\(module.id)")
            }
        }
        ForEach(window.state.modules.filter(\.available), id: \.id) { module in
            module.settings(show: { window.show(module) }, close: close)
        }
    }
}

/// Preserves the original file if reading fails. If writing fails, the interface follows the choices made in the
/// current process.
struct PreferenceWarning: View {
    /// The main window and Settings share the same retry action.
    let settings: WindowPreferences

    var body: some View {
        HStack {
            if settings.value == nil {
                Text("Couldn’t read settings.")
            } else {
                Text("Changes are active but haven’t been saved.")
            }
            Button("Retry") { settings.retry() }.disabled(settings.loading)
        }
        .padding(Layout.rowSpacing)
        .accessibilityIdentifier("settings:warning")
    }
}

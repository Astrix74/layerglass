// Installs the sample module alongside Configuration in a window to verify that the second module works independently.
// The sample implements only `WindowModule` and requires no changes to Configuration.
import Foundation
import Testing

@testable import Layerglass

@MainActor
struct SecondModuleTests {
    /// Configuration and the sample module, registered with shared preferences just as in `WorkspaceWindow`.
    @MainActor private struct TwoModules {
        let settings = WindowPreferences()
        let configuration: ConfigurationModule
        let reading = ReadingModule(id: "reading")
        let state: WindowState

        /// Leaves preferences in the loading state when `loaded` is false.
        init(loaded: Bool = true) {
            configuration = ConfigurationModule(settings: settings, scope: WindowScope())
            state = WindowState(modules: [configuration, reading])
            settings.register(state)
            if loaded { settings.restore(WindowModuleTests.settings()) }
        }
    }

    /// Configuration can't run yet while preferences load at startup. The window waits for it even though the second
    /// module is ready.
    @Test func waitingForPreferencesStaysOnTheFirstModule() {
        let window = TwoModules(loaded: false)
        #expect(!window.configuration.available)
        #expect(window.state.current === window.configuration && !window.reading.running)
        window.settings.restore(WindowModuleTests.settings())
        #expect(window.state.current === window.configuration && window.configuration.running)
    }

    /// Modules that haven't been opened don't start. Disabling Configuration switches the window to the next available
    /// module so it doesn't go blank.
    @Test func turningConfigurationOffMovesToTheNextModule() {
        let window = TwoModules()
        #expect(window.state.current === window.configuration && !window.reading.running)
        window.settings.setEnabled(false, for: "configuration")
        #expect(window.configuration.model == nil)
        #expect(window.state.current === window.reading && window.reading.running)
    }

    /// Disabling and re-enabling Configuration leaves the second module undisturbed while the user is viewing it.
    @Test func switchingConfigurationLeavesTheOpenModuleAlone() throws {
        let window = TwoModules()
        window.state.open(window.reading)
        let session = try #require(window.reading.session)
        window.settings.setEnabled(false, for: "configuration")
        window.settings.setEnabled(true, for: "configuration")
        #expect(window.state.current === window.reading && window.reading.session === session)
        #expect(window.configuration.model != nil)
    }

    /// Each module's switch is saved separately. Configuration keeps the key used by earlier versions.
    @Test func eachModuleKeepsItsOwnSwitch() throws {
        let suite = "layerglass.tests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set(false, forKey: "ConfigurationEnabled")
        let settings = WindowPreferences(defaults: defaults)
        #expect(!settings.isEnabled("configuration") && settings.isEnabled("reading"))
        settings.setEnabled(false, for: "reading")
        settings.setEnabled(true, for: "configuration")
        let reopened = WindowPreferences(defaults: defaults)
        #expect(reopened.isEnabled("configuration") && !reopened.isEnabled("reading"))
    }

    /// When a module asks the window to run its command, the window switches to that module first. The command doesn't
    /// run without a system window.
    @Test func askingForACommandOpensItsModule() throws {
        let settings = WindowPreferences()
        let reading = ReadingModule(id: "reading")
        let window = WorkspaceWindow(settings: settings, modules: [ConfigurationModule(settings: settings, scope: WindowScope()), reading])
        settings.restore(WindowModuleTests.settings())
        let command = try #require(reading.commands.first)
        reading.runCommand?(command)
        #expect(window.state.current === reading && reading.running)
        #expect(reading.session?.history.current == .list)
    }
}

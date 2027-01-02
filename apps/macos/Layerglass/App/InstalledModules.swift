// InstalledModules.make creates each window's browsing modules in sidebar order. All windows share one review backend.
// Each module has its own directory. The modules list in scripts/check-mac.mjs names the module directories to compile
// separately.

/// Creates a separate set of modules for each window. They share the scope selected at the top of the window but keep
/// their data and access grants separate.
@MainActor
enum InstalledModules {
    static let reviews = ReviewCenter()

    /// Creates all modules for one window in sidebar order. The windows share the preferences in `settings`. Creation
    /// doesn't read from disk.
    static func make(settings: WindowPreferences) -> [any WindowModule] {
        let scope = WindowScope()
        return [ConfigurationModule(settings: settings, scope: scope), ImproveModule(settings: settings, scope: scope, reviews: reviews)]
    }
}

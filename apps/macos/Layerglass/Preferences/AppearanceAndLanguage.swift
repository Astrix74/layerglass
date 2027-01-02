// Settings lets the user choose the window appearance and interface language. Layerglass stores the appearance in its
// own preferences and applies it app-wide through `NSApp.appearance`, including menus and the Settings window. macOS
// stores the language in the app's system preferences (`AppleLanguages`). At launch, macOS uses it to choose the text
// for menus, system windows, and Layerglass itself. If the next launch would use a different language, Settings shows a
// "Reopen Now" button that relaunches Layerglass once (see "Read-only and offline" in docs/security-model.md).

import AppKit

extension Appearance {
    /// The appearance passed to the system, or `nil` to follow the system.
    var system: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
}

/// The interface language. Follows the system or uses Simplified Chinese or English.
enum AppLanguage: Hashable, CaseIterable {
    case system
    case chinese
    case english

    /// The key for the app's language preference in system defaults (`AppleLanguages`).
    private static let key = "AppleLanguages"

    /// The value to store for this key. Following the system leaves the key unset.
    private var languages: [String]? {
        switch self {
        case .system: nil
        case .chinese: ["zh-Hans"]
        case .english: ["en"]
        }
    }

    /// The current selection. Reads only the app's own preference because `UserDefaults.standard` falls back to the
    /// system language when the key is missing, making "Follow system" indistinguishable from an explicit choice.
    static var chosen: AppLanguage {
        let domain = Bundle.main.bundleIdentifier.flatMap { UserDefaults.standard.persistentDomain(forName: $0) }
        guard let first = (domain?[key] as? [String])?.first else { return .system }
        return first.hasPrefix("zh") ? .chinese : .english
    }

    /// The language Layerglass would use at next launch with this choice (`en` or `zh-Hans`). When following the
    /// system, uses the system's language order just as macOS does at launch.
    private var wouldUse: String? {
        // The global domain stores the system's language order.
        let system = UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?[Self.key] as? [String]
        return Bundle.preferredLocalizations(from: Bundle.main.localizations, forPreferences: languages ?? system ?? [])
            .first
    }

    /// Reopening Layerglass is necessary only if the next launch would use a different language from the one chosen at
    /// this launch. On an English system, switching from "Follow system" to "English" keeps the interface in English,
    /// so there's no need to reopen.
    var waitsForReopen: Bool {
        wouldUse != Bundle.main.preferredLocalizations.first
    }

    /// Selects this language for the next launch of Layerglass.
    func choose() {
        if let languages {
            UserDefaults.standard.set(languages, forKey: Self.key)
        } else {
            UserDefaults.standard.removeObject(forKey: Self.key)
        }
    }

    /// Opens a new instance in the new language once preferences are saved. On failure, keeps the current instance
    /// running and re-enables the Settings controls.
    @MainActor static func reopen(onFailure: @escaping @MainActor @Sendable () -> Void) {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.createsNewApplicationInstance = true
        configuration.environment = ProcessInfo.processInfo.environment
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: configuration) { _, error in
            let launched = error == nil
            Task { @MainActor in
                if launched { NSApp.terminate(nil) } else { onFailure() }
            }
        }
    }
}

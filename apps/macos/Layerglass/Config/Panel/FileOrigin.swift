// Describes where configuration content comes from. For plists and system preferences, line numbers refer to the text
// the core decoded for display. Preference enforcement status comes from the system.

import Foundation

extension FileOrigin {
    /// Whether locations refer to decoded configuration text.
    var hasDecodedLines: Bool {
        switch self {
        case .disk: false
        case .plist, .preference: true
        }
    }

    /// Explains the source of the text and line numbers on the file card. Describes the source itself when no text is
    /// available. Preserves enforcement status for system preferences.
    func contentNote(readable: Bool) -> String? {
        switch self {
        case .disk:
            return nil
        case .plist:
            return readable
                ? String(localized: "This property list is shown as JSON. Line numbers refer to the decoded content.")
                : String(localized: "Property list")
        case .preference(_, _, let forced):
            if readable {
                return forced
                    ? String(localized: "This system-enforced preference is shown as decoded TOML. Line numbers refer to this content.")
                    : String(localized: "This system preference is shown as decoded TOML. Line numbers refer to this content.")
            }
            return forced ? String(localized: "System-enforced preference") : String(localized: "System preference")
        }
    }
}

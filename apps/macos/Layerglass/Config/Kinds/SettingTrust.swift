// Describes trust for settings. The core determines the status and reason. Original rows, merged results, and details
// share the same English and Simplified Chinese descriptions.

import Foundation

extension SettingTrust {
    /// Distinguishes settings with insufficient evidence from those known to have no effect.
    var isUnknown: Bool {
        if case .unknown = self { return true }
        return false
    }

    /// Why a trust requirement isn't met or can't be confirmed. Settings that meet the requirement need no further
    /// explanation.
    var reason: String? {
        switch self {
        case .satisfied: nil
        case .required: String(localized: "Counts once this folder is trusted")
        case .unknown(let reason):
            switch reason {
            case .unreadable: String(localized: "Git metadata could not be read, so this setting's effect is unknown")
            case .invalid: String(localized: "Git metadata is invalid, so this setting's effect is unknown")
            case .tooLarge: String(localized: "Git metadata exceeds the reading limit, so this setting's effect is unknown")
            case .sparseIndex: String(localized: "The sparse Git index does not list this file, so this setting's effect is unknown")
            }
        }
    }
}

extension SettingExclusion {
    /// Groups settings with insufficient evidence under "Unable to confirm" because they may still take effect. Local
    /// Git data may be unreadable or the tool's rules may be inconclusive.
    var isUnknown: Bool {
        switch self {
        case .trust(let state): state.isUnknown
        case .rule(let state, _): state == .unconfirmed || state == .declared
        case .scope, .codex, .managedBoolean, .managedValue, .invalidRestriction, .managedNull, .lockedBy, .sourceNotSelected: false
        }
    }

    /// Explains the exclusion to the user based on the reason the core recorded. The key name and global filename come
    /// from the current report.
    func explanation(key: String, global: String) -> String {
        switch self {
        case .scope(let allowed):
            String(localized: "Takes effect only in \(allowed.map { $0.label(global: global) }.joined(separator: " / "))")
        case .trust(let state):
            state.reason ?? String(localized: "Unable to confirm")
        case .rule(_, let reason):
            reason.label
        case .codex(let reason):
            reason.reason(key: key)
        case .managedBoolean:
            String(localized: "This administrator setting requires a boolean value")
        case .managedValue:
            String(localized: "This value does not meet the requirements for the administrator setting")
        case .invalidRestriction:
            String(localized: "A restriction in this administrator file is invalid, so its related permission is ignored")
        case .managedNull:
            String(localized: "Claude Code treats null in administrator settings as unset")
        case .lockedBy(let key):
            String(localized: "Not used because of \(key)")
        case .sourceNotSelected:
            String(localized: "The precedence rules did not select this source for the setting")
        }
    }
}

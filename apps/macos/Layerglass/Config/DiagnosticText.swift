// Bilingual reasons, impacts and remedies for inline diagnostics, selected by fixed reason codes from Rust.

import SwiftUI

extension ConfigurationDiagnostic {
    /// A one-line explanation. Syntax errors use the line and column identified by the reader.
    var summary: String {
        switch reason {
        case .syntax(let error): error.sentence
        case .limit: String(localized: "Configuration check reached a reading limit")
        case .unreadable: String(localized: "Configuration could not be read")
        case .reference(let problem):
            target.map { String(localized: "\(problem.summary): \($0)") } ?? problem.summary
        case .invalidPlist: String(localized: "Invalid configuration property list")
        case .invalidPreference: String(localized: "Invalid encoded configuration in system preferences")
        case .structure(.object): String(localized: "Expected a configuration object")
        case .structure(.list): String(localized: "Expected a configuration list")
        case .requiredFields(let fields): String(localized: "Missing or invalid fields: \(fields.formatted(.list(type: .and)))")
        case .transportConflict: String(localized: "Incompatible MCP transport fields")
        case .languageConflict(let suffix): String(localized: "Multiple language servers claim \(suffix)")
        case .settingLocation: String(localized: "This setting belongs in another file")
        case .invalidSetting: String(localized: "This setting has an invalid value")
        case .preventsStartup: String(localized: "The whole configuration cannot load with this setting")
        case .refusedValue(let key, let place, let expected): expected.sentence(key: key, place: place)
        case .unavailableProvider: String(localized: "This model provider is not available")
        case .agentName: String(localized: "Invalid subagent name")
        case .headerTooLarge: String(localized: "Frontmatter is larger than 64 KB")
        case .unknownType: String(localized: "Support for this type could not be confirmed")
        case .skippedHook: String(localized: "Codex skips this Hook type")
        case .pluginMissing: String(localized: "Enabled plugin is missing")
        case .pluginUnavailable: String(localized: "Plugin installation could not be confirmed")
        case .pluginConflict: String(localized: "Plugin manifest conflicts with the marketplace entry")
        }
    }

    var isSyntaxError: Bool { if case .syntax = reason { true } else { false } }

    /// The explanation beside the source line. The line number and path as written are already on the left, so it omits
    /// both.
    var lineNote: String {
        switch reason {
        case .syntax(let error): error.code.reason
        case .reference(let problem): problem.summary
        default: summary
        }
    }

    /// The impact shown in details. A confirmed format or structure error is separate from whether the tool currently
    /// uses the item.
    var impact: String {
        switch state {
        case .unknown: String(localized: "The files on this Mac don’t show whether this will load.")
        case .inactive: String(localized: "This definition is not loaded in the current scope.")
        case .problem where blocksConfiguration:
            String(localized: "Until this is fixed, the command line does not start and the desktop app cannot use this configuration.")
        case .problem:
            switch reason {
            case .settingLocation, .invalidSetting:
                String(localized: "The value as written does not take effect.")
            case .syntax, .invalidPlist, .invalidPreference:
                String(localized: "Settings that depend on this source cannot be confirmed.")
            case .reference(.importLimit):
                String(localized: "This import will not be read.")
            case .reference:
                String(localized: "What needs this file will not work until the reference is fixed.")
            case .headerTooLarge:
                String(localized: "This file is not loaded.")
            default:
                String(localized: "This definition cannot be used as written.")
            }
        }
    }

    /// Suggests a step the user can take based on the same reason. Combines only official field names and fixed text.
    var repair: String {
        switch reason {
        case .syntax where state == .unknown:
            String(localized: "The tool replaces {env:…} and {file:…} before reading this file. Check the result in the tool.")
        case .syntax: String(localized: "Correct the format at the indicated location, then save the file.")
        case .limit: String(localized: "Review the file directly or reduce its size or nesting.")
        case .unreadable: String(localized: "Check that the configuration is available locally and readable.")
        case .reference(let problem):
            switch problem {
            case .importLimit: String(localized: "Import the file from an earlier point in the chain.")
            case .outsideScope, .multipleLinks: String(localized: "Review the original file in the tool that owns it.")
            case .network, .unavailable: String(localized: "Check that the target is available locally and readable.")
            // Commands that bypass the shell don't expand ~, so it becomes a directory name in the middle of the path.
            case .missing where target?.contains("/~/") == true:
                String(localized: "This command doesn’t go through a shell, so ~ is read as a folder name. Write the full path.")
            default: String(localized: "Restore the referenced file or correct the path in the declaration.")
            }
        case .invalidPlist, .invalidPreference: String(localized: "Ask the administrator to verify the configuration at this source.")
        case .requiredFields, .structure: String(localized: "Check the required fields and their types in the official documentation.")
        case .transportConflict: String(localized: "Check the highlighted fields. Use command with local options or url with HTTP options.")
        case .languageConflict:
            String(localized: "Only the first registered server handles this extension. Check registration in the Errors tab of /plugin.")
        case .settingLocation(let allowed):
            String(localized: "Move this setting to \(allowedPlaces(allowed)).")
        case .invalidSetting: String(localized: "Check the allowed values for this key in the official documentation.")
        case .preventsStartup: String(localized: "This setting is no longer supported. Remove it or use its replacement.")
        case .refusedValue(_, _, let expected):
            if expected.contains(.absent) {
                String(localized: "Remove this key, or check where it belongs in the official documentation.")
            } else if expected.contains(where: \.isUnquoted) {
                String(localized: "Write numbers, true and false without quotes. The official documentation lists the allowed values.")
            } else {
                String(localized: "Check the allowed values for this key in the official documentation.")
            }
        case .unavailableProvider:
            String(localized: "Define this provider in the configuration file or choose one that is available.")
        case .agentName: String(localized: "Use a name that follows the subagent naming rules.")
        case .headerTooLarge: String(localized: "Shorten the frontmatter to 64 KB or less, then save the file.")
        case .unknownType: String(localized: "Check which types the installed version supports.")
        case .skippedHook: String(localized: "Choose a Hook type that Codex runs.")
        case .pluginMissing: String(localized: "Install the plugin or remove its enable setting.")
        case .pluginUnavailable: String(localized: "Check the plugin's installation record and local folder.")
        case .pluginConflict: String(localized: "Check the manifest and marketplace declaration for overlapping fields.")
        }
    }

    /// Uses the configuration page's existing names for places where the setting can be written.
    private func allowedPlaces(_ allowed: [Scope]) -> String {
        allowed.map { $0.label(global: String(localized: "the tool's own settings file")) }
            .formatted(.list(type: .or))
    }
}

extension [Expected] {
    /// Explains what to write for a key with an invalid value. The `place` argument gives the position in a list. If a
    /// field is missing, identifies only that field.
    func sentence(key: String, place: UInt32?) -> String {
        let missing: [String] = compactMap { if case .field(let name) = $0 { name } else { nil } }
        if !missing.isEmpty { return String(localized: "Missing \(missing.formatted(.list(type: .or)))") }
        if contains(.absent) { return String(localized: "\(key) is not accepted here") }
        if isEmpty { return String(localized: "This setting has an invalid value") }
        let labels = flatMap(\.labels).formatted(.list(type: .or))
        guard let place else { return String(localized: "\(key) should be \(labels)") }
        return String(localized: "Item \(String(place)) of \(key) should be \(labels)")
    }
}

extension Expected {
    /// Numbers and booleans appear without quotes.
    fileprivate var isUnquoted: Bool {
        switch self {
        case .switch, .number, .positive, .between, .whole: true
        case .text, .word, .shortcut, .list, .table, .field, .absent: false
        }
    }

    /// The accepted values. A boolean has two possible forms and each other value has one.
    fileprivate var labels: [String] { self == .switch ? ["true", "false"] : [label] }

    /// The label for one accepted form. Preserves literal words and omits thousands separators from numbers.
    private var label: String {
        switch self {
        case .text: String(localized: "text")
        case .word(let text): text
        case .shortcut: String(localized: "a shortcut such as \("ctrl-a")")
        case .number: String(localized: "a number")
        case .positive: String(localized: "a number greater than 0")
        case .between(let least, nil): String(localized: "a number of at least \(least)")
        case .between(let least, let most?): String(localized: "a number from \(least) to \(most)")
        case .whole(.min, .max): String(localized: "a whole number")
        case .whole(let least, let most) where least == most: String(least)
        case .whole(let least, .max): String(localized: "a whole number of at least \(String(least))")
        case .whole(let least, let most):
            String(localized: "a whole number from \(String(least)) to \(String(most))")
        case .list: String(localized: "a list")
        case .table: String(localized: "a table")
        case .field(let name): name
        case .switch, .absent: ""
        }
    }
}

extension ReferenceProblem {
    /// A one-sentence explanation beside a reference. Distinguishes missing targets, dangling links and limits on what
    /// can be checked.
    var summary: String {
        switch self {
        case .missing: String(localized: "File not found")
        case .brokenLink: String(localized: "The link cannot reach its target")
        case .wrongType: String(localized: "The target is not a regular file")
        case .outsideScope: String(localized: "The link points outside the authorized scope")
        case .multipleLinks: String(localized: "The file has multiple hard links")
        case .unavailable: String(localized: "The target could not be checked")
        case .network: String(localized: "The target is on a network location")
        case .importLimit: String(localized: "Import depth limit reached")
        }
    }
}

extension DiagnosticState {
    /// The icon and color together distinguish issues that need attention from cases that can't be confirmed.
    var symbol: String {
        switch self {
        case .problem: "exclamationmark.triangle.fill"
        case .inactive: "minus.circle"
        case .unknown: "questionmark.circle"
        }
    }

    /// Only configurations that need attention use the warning color.
    var tint: Color { self == .problem ? .orange : .secondary }
}

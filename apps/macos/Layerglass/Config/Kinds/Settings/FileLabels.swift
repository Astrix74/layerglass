// Builds localized labels from each settings file's scope and role. The settings list and detail view share labels so
// users can match sources.

import Foundation

extension FileRole {
    /// Identifies the type of settings beside the file path on the card. For profiles, uses the filename `name` to show
    /// the profile name.
    func label(name: String) -> String {
        switch self {
        case .userSettings: String(localized: "Personal settings")
        case .managedSettings: String(localized: "Administrator's settings")
        case .globalConfig: String(localized: "Global config")
        case .keybindings: String(localized: "Keyboard shortcuts")
        case .projectSettings: String(localized: "Project settings")
        case .localSettings: String(localized: "Local settings (this Mac only)")
        case .codexConfig: String(localized: "Personal config")
        case .codexProfile:
            // The profile name is the filename without `.config.toml` (see "Profiles" in the official config-advanced
            // guide).
            String(localized: "Profile \(Self.profileName(name)): only with --profile \(Self.profileName(name))")
        case .codexProjectConfig: String(localized: "Project config")
        case .codexSystemConfig: String(localized: "This Mac's defaults")
        case .codexManagedConfig: String(localized: "Administrator's config")
        case .codexRequirements: String(localized: "Administrator's requirements")
        case .codexInstructions: String(localized: "Instructions")
        }
    }

    /// The name portion of the profile filename `<name>.config.toml`.
    private static func profileName(_ file: String) -> String {
        file.hasSuffix(".config.toml") ? String(file.dropLast(".config.toml".count)) : file
    }
}

extension Scope {
    /// Names the file type a key requires in "Takes effect only in …". The global configuration file belongs to this
    /// setup, and `global` is its path.
    func label(global: String) -> String {
        switch self {
        case .user: String(localized: "personal settings")
        case .project: String(localized: "project settings")
        case .local: String(localized: "local settings")
        case .managed: String(localized: "administrator's settings")
        case .global: global
        }
    }
}

extension ParseErrorCode {
    /// One sentence explaining why the file can't be read past this point.
    var reason: String {
        switch self {
        case .tomlSyntax: String(localized: "The file isn't valid TOML here")
        case .yamlSyntax: String(localized: "The YAML structure is invalid here")
        case .yamlAliasLimit: String(localized: "YAML references form a cycle or expand beyond the limit")
        case .empty: String(localized: "No settings in this file")
        case .byteOrderMark: String(localized: "An invisible byte order mark comes before the first character")
        case .expectedValue: String(localized: "A value should start here")
        case .expectedKey: String(localized: "A key should start here, in double quotes for JSON")
        case .expectedColon: String(localized: "A colon should come after the key")
        case .expectedCommaOrBrace: String(localized: "A comma or } should come first")
        case .expectedCommaOrBracket: String(localized: "A comma or ] should come first")
        case .trailingComma: String(localized: "One comma too many before the closing bracket")
        case .comment: String(localized: "JSON doesn't allow comments")
        case .unclosedComment: String(localized: "The comment isn't closed")
        case .unclosedString: String(localized: "The quotes on this line aren't closed")
        case .badEscape: String(localized: "The backslash doesn't start a valid escape")
        case .controlCharacter: String(localized: "A tab or control character is typed straight into a string")
        case .badNumber: String(localized: "The number isn't written the JSON way")
        case .extraText: String(localized: "Something more comes after the end")
        case .tooDeep: String(localized: "Nested too deep to read")
        }
    }
}

extension ParseError {
    /// The settings card and detail column both use the form "Line 5: A comma or } should come first".
    var sentence: String {
        String(localized: "Line \(line): \(code.reason)")
    }
}

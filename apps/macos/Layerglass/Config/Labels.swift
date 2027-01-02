// Formats report values in the configuration module to show who handles requests and where Layerglass looked for
// missing tools. Localizable.xcstrings supplies all interface text in English and Simplified Chinese. Tool and cloud
// platform names are the same in both languages.

import Foundation

extension HookContext {
    /// Shows when a front matter hook registers and which component owns it.
    var label: String {
        if kind == .skills { return String(localized: "After invoking Skill \(name)") }
        return String(localized: "While subagent \(name) runs")
    }
}

extension ProviderIssue {
    /// How much the saved configuration or sign-in files tell us.
    var label: String {
        switch self {
        case .noRecord: String(localized: "No login record in files")
        case .unreadable: String(localized: "Could not read provider information")
        case .unknown: String(localized: "Provider unknown")
        case .notAllowed: String(localized: "Provider not allowed by the administrator")
        }
    }
}

extension Provider {
    /// Identifies who handles requests by subscription name, API key, provider hostname, or cloud platform.
    var label: String {
        switch self {
        case .accountRecord(let plan):
            plan ?? String(localized: "Account")
        case .apiKey:
            String(localized: "API key")
        case .endpoint(let host):
            host
        case .cloud(let cloud):
            cloud.label
        }
    }
}

extension Cloud {
    /// The cloud platform's product name, identical in both languages.
    var label: String {
        switch self {
        case .bedrock: "Amazon Bedrock"
        case .vertex: "Google Cloud Agent Platform"
        case .foundry: "Microsoft Foundry"
        }
    }
}

extension ToolId {
    /// Lists the locations checked for this tool's installation on the Overview card and tool page. The core registry
    /// supplies the locations. This property only puts them into words.
    var placesLookedIn: [String] {
        checkedPlaces(tool: self).map { place in
            switch place {
            case .folder(let path): path
            case .command(let name): String(localized: "\(name) command")
            case .application(let name): "\(name).app"
            case .homebrew(let name): String(localized: "Homebrew \(name)")
            case .npm(let name): String(localized: "npm global \(name)")
            }
        }
    }
}

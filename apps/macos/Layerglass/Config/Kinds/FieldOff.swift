// Details retain the original field value. This code translates all reasons the core gives for fields having no effect.

import Foundation

extension FieldOff {
    /// The reason shown below a field value when it has no effect.
    var reason: String {
        switch self {
        case .pluginSubagent: String(localized: "Doesn't apply to a plugin's subagent")
        case .mainSession: String(localized: "Written here it doesn't count: this follows the main session")
        case .pluginOnly: String(localized: "The administrator's hooks restriction disables this field")
        case .repositoryMonitor: String(localized: "Repository plugins do not load background monitors")
        }
    }
}

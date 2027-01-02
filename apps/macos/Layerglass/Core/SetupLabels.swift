// All modules describe setup locations, how setups were found, and whether tools are installed in the same terms. The
// string catalog (Localizable.xcstrings) supplies all interface text in English and Chinese.

import Foundation

extension SetupHow {
    /// How Layerglass found the setup, such as "The default place".
    var label: String {
        switch self {
        case .default:
            String(localized: "The default place")
        case .shell(let file, let variable):
            String(localized: "\(variable) set in \(file)")
        case .added:
            String(localized: "A folder you added")
        }
    }
}

extension ToolStatus {
    var available: Bool { self == .installed || self == .configurationOnly || self == .globalRecordOnly }

    /// Shows the actual file when only a global record was found. Otherwise shows the tool's configuration folder.
    func location(of setup: Setup) -> String { self == .globalRecordOnly ? setup.global : setup.home }

    /// The local discovery status when there's no version to show. For an installed tool, the header shows the version
    /// directly.
    var label: String? {
        switch self {
        case .installed: nil
        case .configurationOnly, .globalRecordOnly, .projectOnly: String(localized: "Configuration files only")
        case .notFound: String(localized: "Not found")
        case .unreadable: String(localized: "Could not check configuration location")
        }
    }
}

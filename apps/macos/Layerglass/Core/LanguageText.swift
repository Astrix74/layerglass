// Selects the Chinese or English text from the core and maps the interface language to the core's `Language`, which
// determines kind names in search results.

import Foundation

extension Language {
    /// The current interface language follows the system and app settings. It's `.zh` when the app uses Simplified
    /// Chinese and `.en` otherwise.
    static var current: Language {
        Bundle.main.preferredLocalizations.first?.hasPrefix("zh") == true ? .zh : .en
    }
}

extension Bilingual {
    /// The version of this text in `language`.
    func text(_ language: Language) -> String {
        switch language {
        case .en: en
        case .zh: zh
        }
    }

    /// The version of this text in the current interface language.
    var current: String { text(.current) }
}

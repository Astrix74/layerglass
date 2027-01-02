// Maps the core's TokenKind to AppKit colors and font styles. The file renderer uses these attributes to build
// attributed text. Colors follow the system appearance.

import AppKit

extension TokenKind {
    /// The color of this text segment, or `nil` to use the body text color.
    var color: NSColor? {
        switch self {
        case .key: .systemIndigo
        case .string: .systemGreen
        case .number: .systemOrange
        case .keyword: .systemPurple
        case .comment: .secondaryLabelColor
        case .link: .systemBlue
        case .heading, .strong, .emphasis: nil
        }
    }

    var isBold: Bool {
        self == .heading || self == .strong
    }

    var isItalic: Bool {
        self == .emphasis
    }
}

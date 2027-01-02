// Formats each `Value` on one line after the core masks it. Lists and detail views both show scalar contents and the
// size of arrays and objects.

import Foundation

extension Shape {
    /// Whether the value is a list or object. The list row counts immediate children. The detail column can expand all
    /// descendants one level at a time.
    var isNested: Bool {
        switch self {
        case .list, .map: true
        case .string, .literal: false
        }
    }
}

extension Value {
    /// A one-line summary. Lists and objects show a count such as "3 items", empty strings show `""`, and other values
    /// appear as written in the file.
    var summary: String {
        ValueText.summary(shape: shape, text: text, count: count)
    }

    /// Compares visible content. Node IDs and line numbers can differ between the original and merged trees. Masked
    /// values from different files each need their own reveal control.
    func hasSameContent(as other: Value) -> Bool {
        guard shape == other.shape, text == other.text, count == other.count, secret == other.secret,
            secret == nil || written?.file == other.written?.file, entries.count == other.entries.count
        else { return false }
        return zip(entries, other.entries).allSatisfy { left, right in
            left.depth == right.depth && left.name == right.name && left.shape == right.shape
                && left.text == right.text && left.count == right.count && left.secret == right.secret
                && (left.secret == nil || left.written?.file == right.written?.file)
        }
    }
}

extension Entry {
    /// A one-line summary of a list or object item in the same format as `Value.summary`.
    var summary: String {
        ValueText.summary(shape: shape, text: text, count: count)
    }
}

/// Formatting shared by `Value` and `Entry`.
enum ValueText {
    /// Formats the value according to its `shape`. The original spelling is in `text`, and `count` gives the number of
    /// items in a list or object.
    static func summary(shape: Shape, text: String, count: UInt32) -> String {
        if shape.isNested {
            return String(localized: "\(Int(count)) items")
        }
        return shape == .string && text.isEmpty ? "\"\"" : text
    }
}

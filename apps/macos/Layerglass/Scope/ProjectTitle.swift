// Project names in the toolbar, titles, and lists.

import Foundation

extension ProjectRow {
    /// The folder containing the project, given by the path without its last component.
    var parent: String {
        (path as NSString).deletingLastPathComponent
    }

    /// The display name. Appends the parent folder when another project has the same name.
    func title(repeated: Bool) -> String {
        repeated ? "\(name) — \(parent)" : name
    }
}

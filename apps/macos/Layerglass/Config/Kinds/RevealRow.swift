// Only the search target reports its ID to `WorkspaceScroll`. Ordinary kind changes scroll to the top immediately,
// while jumps to a row wait for layout.

import SwiftUI

/// A search target that has entered the list layout. Old content may still be in the view tree as it fades out, so
/// `WorkspaceScroll` checks the current request.
struct RevealedRowPreference: PreferenceKey {
    /// The list hasn't laid out the target row yet.
    static let defaultValue: String? = nil

    /// Each search target corresponds to one row. Keeps the ID reported during this layout pass.
    static func reduce(value: inout String?, nextValue: () -> String?) {
        value = nextValue() ?? value
    }
}

extension View {
    /// Adds a scroll anchor to item `id` and reports it to the enclosing list when search targets it.
    func revealedBySearch(id: String, wanted: Bool) -> some View {
        self.id(id).preference(key: RevealedRowPreference.self, value: wanted ? id : nil)
    }
}

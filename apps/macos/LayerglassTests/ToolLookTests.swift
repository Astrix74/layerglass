// Each tool has its own badge. Initials distinguish tools even when no app icon is available.

import Testing

@testable import Layerglass

struct ToolLookTests {
    @Test func everyToolHasItsOwnInitialsAndIcon() {
        let looks = ToolId.supported.map(ToolLook.of)
        #expect(Set(looks.map(\.initials)).count == looks.count)
        #expect(looks.allSatisfy { !$0.apps.isEmpty })
        #expect(Set(looks.flatMap(\.apps)).count == looks.map(\.apps.count).reduce(0, +))
    }
}

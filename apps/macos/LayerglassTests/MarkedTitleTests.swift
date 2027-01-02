// Highlights search result titles using UTF-16 match ranges. Covers Chinese text, emoji, empty ranges, and ranges
// extending past the end of the text.

import SwiftUI
import Testing

@testable import Layerglass

struct MarkedTitleTests {
    /// Extracts matches with a background color in display order.
    private func marked(_ marked: AttributedString) -> [String] {
        marked.runs.compactMap { run in
            run.backgroundColor == nil ? nil : String(marked[run.range].characters)
        }
    }

    @Test func hitsCountUTF16UnitsSoChineseAndEmojiMarkTheRightLetters() {
        #expect(
            marked(Marked.title("deploy 部署", hits: [Hit(start: 0, end: 3), Hit(start: 7, end: 9)])) == ["dep", "部署"])
        // The rocket emoji takes two UTF-16 code units. With the following space, "ship" starts at 3.
        #expect(marked(Marked.title("🚀 ship", hits: [Hit(start: 3, end: 7)])) == ["ship"])
    }

    @Test func aHitPastTheEndIsCutThereAndAnEmptyOneMarksNothing() {
        #expect(marked(Marked.title("mcp", hits: [Hit(start: 1, end: 10)])) == ["cp"])
        #expect(marked(Marked.title("mcp", hits: [Hit(start: 2, end: 2), Hit(start: 5, end: 9)])).isEmpty)
    }
}

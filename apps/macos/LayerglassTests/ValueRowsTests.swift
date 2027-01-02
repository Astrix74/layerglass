// Tests expansion, array positions, and sources in a complete value tree. All values are built in memory. File IDs
// verify that each leaf retains its actual source.

import Testing

@testable import Layerglass

struct ValueRowsTests {
    /// Creates a node with a stable ID and source, omitting fields irrelevant to the rule under test.
    private func entry(
        _ id: String, depth: UInt32, name: String? = nil, shape: Shape = .string,
        file: String = "source", line: UInt32 = 1, count: UInt32 = 0, secret: UInt32? = nil
    ) -> Entry {
        Entry(
            id: id, depth: depth, name: name,
            written: Written(file: file, lines: Lines(from: line, to: line)),
            shape: shape, text: secret == nil ? id : "••••••••", secret: secret, count: count)
    }

    @Test func expandingAContainerShowsAllItsDirectChildrenAndKeepsDeeperBranchesClosed() {
        let entries = [
            entry("root", depth: 0, name: "options", shape: .map, count: 2),
            entry("nested", depth: 1, name: "modes", shape: .list, count: 2),
            entry("first", depth: 2),
            entry("second", depth: 2),
            entry("sibling", depth: 1, name: "enabled"),
            entry("after", depth: 0, name: "other"),
        ]
        #expect(ValueRows.visible(entries, expanded: []).map(\.id) == ["root", "after"])
        #expect(ValueRows.visible(entries, expanded: ["root"]).map(\.id) == ["root", "nested", "sibling", "after"])
        #expect(ValueRows.visible(entries, expanded: ["root", "nested"]).map(\.id) == entries.map(\.id))
        #expect(ValueRows.visible(entries, expanded: ["nested"]).map(\.id) == ["root", "after"])
    }

    @Test func arrayPositionsRestartForEachParentAndNamesRemainUnchanged() {
        let entries = [
            entry("a", depth: 0, shape: .list, count: 2),
            entry("a0", depth: 1), entry("a1", depth: 1),
            entry("b", depth: 0, shape: .list, count: 1), entry("b0", depth: 1),
            entry("named", depth: 0, name: "the key"),
        ]
        let rows = ValueRows.visible(entries, expanded: ["a", "b"])
        #expect(rows.map(\.name) == ["[0]", "[0]", "[1]", "[1]", "[0]", "the key"])
    }

    @Test func allSupportedLevelsRemainAvailableWhenTheirParentsAreExpanded() {
        let entries = (0..<256).map { level in
            entry("node-\(level)", depth: UInt32(level), shape: level == 255 ? .string : .map, count: level == 255 ? 0 : 1)
        }
        let expanded = Set(entries.map(\.id))
        #expect(ValueRows.visible(entries, expanded: expanded).count == entries.count)
        #expect(ValueRows.visible(entries, expanded: []).count == 1)
    }

    @Test func aReformattedTreeKeepsItsExpandedIDsAndEachLeafsOwnSecretSource() {
        let original = [
            entry("container", depth: 0, name: "merged", shape: .map, count: 2),
            entry("personal", depth: 1, name: "PERSONAL_TOKEN", file: "personal-file", line: 2, secret: 0),
            entry("project", depth: 1, name: "PROJECT_TOKEN", file: "project-file", line: 9, secret: 0),
        ]
        let reformatted = original.map { node in
            Entry(
                id: node.id, depth: node.depth, name: node.name,
                written: node.written.map { Written(file: $0.file, lines: Lines(from: $0.lines.from + 10, to: $0.lines.to + 10)) },
                shape: node.shape, text: node.text, secret: node.secret, count: node.count)
        }
        let rows = ValueRows.visible(reformatted, expanded: ["container"])
        #expect(rows.map(\.id) == original.map(\.id))
        #expect(rows[1].entry.written?.file == "personal-file")
        #expect(rows[2].entry.written?.file == "project-file")
        #expect(rows[1].entry.secret == 0 && rows[2].entry.secret == 0)
        #expect(rows[1].entry.written?.lines.from == 12)
    }
}

@MainActor
struct ValueExpansionMemoryTests {
    @Test func expansionBelongsToTheCurrentDetailItemAndClosingForgetsIt() {
        let memory = PanelMemory()
        memory.expandedValues[.item("one")] = ["same-source-node"]
        #expect(memory.expandedValues[.item("two")] == nil)
        memory.expandedValues[.item("two")] = ["other-node"]
        #expect(memory.expandedValues[.item("one")] == ["same-source-node"])
        memory.forget()
        #expect(memory.expandedValues.isEmpty)
    }
}

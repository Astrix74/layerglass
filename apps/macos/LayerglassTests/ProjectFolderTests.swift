// Each project item belongs to the group for the folder that contains it.

import Testing

@testable import Layerglass

struct ProjectFolderTests {
    @Test func projectItemsAreGroupedByTheFolderTheyAreReallyIn() {
        let paths = [
            "~/app/.claude/skills/a/SKILL.md", "~/app/packages/web/.claude/skills/b/SKILL.md", "~/app/.claude/skills/c/SKILL.md",
            "~/app/.claude/commands/d.md", "~/app/.claude/skills-old/e/SKILL.md",
        ]
        let files = paths.map { path in
            FileMeta(
                id: path, real: path, path: path, name: "SKILL.md", origin: .disk, lang: .markdown, state: .text, lines: 1, bytes: 1,
                secrets: 0, linkTo: nil, revision: "1", role: nil, error: nil, definitionIssues: [])
        }
        let items = paths.map { path in
            Item(
                id: path, group: .plain, source: .project, plugin: nil, name: path, file: path, lines: nil,
                detail: .outputStyle(OutputStyle(description: nil, inUse: false, fields: [])))
        }
        let index = ReportIndex(report: Report(registeredFolders: [], tools: [], files: files, folderLinks: []), setups: [])
        let found = SourceGroups.projectFolders(items, places: [".claude/skills", ".claude/commands"], index: index)
        #expect(found.map(\.place) == ["~/app/.claude/skills", "~/app/packages/web/.claude/skills", "~/app/.claude/commands", nil])
        #expect(found.map(\.items.count) == [2, 1, 1, 1])
    }
}

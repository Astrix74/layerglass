// The Source files page lists the specified directory first, followed by personal and system directories. Chains of
// directories with only one child can collapse, and names follow Finder's sort order.

import Testing

@testable import Layerglass

struct FileTreeTests {
    /// Creates file metadata with a test ID for the specified path.
    private func file(_ path: String) -> (SetupFile, FileMeta) {
        let meta = FileMeta(
            id: path, real: path, path: path, name: String(path.split(separator: "/").last ?? ""),
            origin: .disk, lang: .text, state: .text,
            lines: 1, bytes: 1, secrets: 0, linkTo: nil, revision: "r", role: nil, error: nil, definitionIssues: [])
        return (SetupFile(file: path, kinds: [], idle: false, linked: false), meta)
    }

    @Test func groupsFollowTheFoldersAskedForThenHomeThenSystem() {
        let paths = [
            "/Library/Application Support/ClaudeCode/managed-settings.json", "~/.claude.json",
            "~/.claude/settings.json", "~/work/app/CLAUDE.md", "~/.agents/skills/x/SKILL.md",
        ]
        let files = paths.map(file)
        let tops = FileTree.topFolders(
            files.map(\.0), metas: Dictionary(uniqueKeysWithValues: files.map { ($0.1.id, $0.1) }),
            first: ["~/work/app", "~/.claude"])
        #expect(
            tops.map(\.path) == [
                "~/work/app", "~/.claude", "~", "~/.agents", "/Library/Application Support/ClaudeCode",
            ])
    }

    @Test func largeSiblingGroupsKeepEveryFileAndSortNumerically() throws {
        let files = (1...750).reversed().map { file("~/.claude/skills/demo-\($0)/SKILL.md") }
        let groups = FileTree.topFolders(
            files.map(\.0), metas: Dictionary(uniqueKeysWithValues: files.map { ($0.1.id, $0.1) }),
            first: ["~/.claude"])
        let root = try #require(groups.first?.tree)
        let skills = try #require(root.folders.first)
        #expect(root.count == files.count)
        #expect(skills.count == files.count)
        #expect(skills.folders.map(\.name) == (1...750).map { "demo-\($0)" })
        #expect(skills.folders.flatMap(\.files).map(\.meta.id) == files.reversed().map(\.1.id))
    }

    @Test func aFolderHoldingOnlyOneFolderShowsAsOneRow() {
        let files = ["~/.claude/plugins/cache/m/figma/2.3.0/a.md", "~/.claude/plugins/cache/m/figma/2.3.0/b.md"]
            .map(file)
        let tops = FileTree.topFolders(
            files.map(\.0), metas: Dictionary(uniqueKeysWithValues: files.map { ($0.1.id, $0.1) }),
            first: ["~/.claude"])
        let tree = tops[0].tree
        #expect(tree.folders.map(\.name) == ["plugins/cache/m/figma/2.3.0"])
        #expect(tree.folders[0].files.map(\.name) == ["a.md", "b.md"])
        #expect(tree.count == 2)
    }

    @Test func systemPreferencesUseTheirDomainAndExactKeyNames() {
        let keys = ["config_toml_base64", "requirements_toml_base64"]
        let files = keys.map { key in
            FileMeta(
                id: key, real: key, path: "com.openai.codex / \(key)", name: key,
                origin: .preference(domain: "com.openai.codex", key: key, forced: true),
                lang: .toml, state: .text, lines: 1, bytes: 1, secrets: 0, linkTo: nil,
                revision: "r", role: nil, error: nil, definitionIssues: [])
        }
        let tops = FileTree.topFolders(
            keys.map { SetupFile(file: $0, kinds: [], idle: false, linked: false) },
            metas: Dictionary(uniqueKeysWithValues: files.map { ($0.id, $0) }), first: ["~/.codex"])
        #expect(tops.map(\.path) == ["com.openai.codex"])
        #expect(tops.first?.tree.files.map(\.name) == keys)
        #expect(tops.first?.tree.count == 2)
    }
}

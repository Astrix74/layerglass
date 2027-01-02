// When an entire directory is a symbolic link, both the group name in the list and the path in the detail view show its
// real location.

import Testing

@testable import Layerglass

/// Resolves actual locations using the directory links in the report.
struct FolderLinkTests {
    /// A lookup table with one directory link.
    private let index = ReportIndex(
        report: Report(
            registeredFolders: [], tools: [], files: [],
            folderLinks: [FolderLink(path: "~/.claude/skills", target: "~/dotfiles/skills")]), setups: [])

    /// Resolves files and folders under the link against its real location. Excludes the link itself and neighboring
    /// directories.
    @Test func aPathInsideALinkedFolderHasARealPlace() {
        #expect(index.realPlace("~/.claude/skills/deploy") == "~/dotfiles/skills/deploy")
        #expect(index.realPlace("~/.claude/skills/deploy/SKILL.md") == "~/dotfiles/skills/deploy/SKILL.md")
        #expect(index.realPlace("~/.claude/skills") == nil)
        #expect(index.realPlace("~/.claude/skills-old/deploy") == nil)
        #expect(index.realPlace("~/.claude/settings.json") == nil)
    }

    /// Shows both paths beside the group name. When no link is involved, shows only the path the tool uses.
    @Test func aGroupNamesBothPlaces() {
        let place = "~/.claude/skills"
        #expect(KindSections.linked(place, to: index.folderLinks[place]) == "~/.claude/skills → ~/dotfiles/skills")
        #expect(KindSections.linked("~/.claude/agents", to: index.folderLinks["~/.claude/agents"]) == "~/.claude/agents")
    }
}

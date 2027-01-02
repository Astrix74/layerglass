// Empty kinds suggest where to put files based on whether the user is on a tool or project page. Kinds without a
// project directory still point to the configuration directory or show their own guidance.

import Testing

@testable import Layerglass

struct EmptyHintTests {
    /// Creates a Claude Code setup in ~/.claude with no items yet.
    private let setup = Setup(
        id: "claudeCode:~/.claude", how: .default, home: "~/.claude", global: "~/.claude.json", provider: nil,
        providerIssue: .noRecord, login: .missing, kinds: [], files: [], projects: [])

    @Test func oneBrokenSourceDoesNotMakeItsDependentKindsLookEmpty() {
        let source = DiagnosticSource(file: "settings", item: nil, lines: nil)
        let issue = ConfigurationDiagnostic(
            id: "config", kind: .settings, state: .problem,
            reason: .invalidPlist, target: nil, source: source, related: [], aliases: [], affected: [.plugins, .codeIntelligence],
            blocksConfiguration: false)
        let index = DiagnosticIndex([issue], incomplete: [.codeIntelligence])
        #expect(index.all.count == 1)
        #expect(index.incomplete.contains(.codeIntelligence))
        #expect(index.categories[.codeIntelligence]?.first?.source.file == "settings")
        #expect(!index.incomplete.contains(.codexPlugins))
    }

    /// A diagnostic. When `item` is empty, the diagnostic applies to the whole file.
    private func issue(
        _ id: String, _ kind: KindId, _ state: DiagnosticState, item: String?, affected: [KindId] = []
    ) -> ConfigurationDiagnostic {
        ConfigurationDiagnostic(
            id: id, kind: kind, state: state, reason: .invalidPlist, target: nil,
            source: DiagnosticSource(file: "settings", item: item, lines: nil), related: [], aliases: [], affected: affected,
            blocksConfiguration: false)
    }

    /// A kind with no items.
    private func kind(_ id: KindId) -> Kind { Kind(id: id, files: [], items: [], unread: []) }

    @Test func anUncheckedKindIsMentionedOnlyWhenNoFindingExplainsIt() {
        let kinds = [kind(.settings), kind(.mcp), kind(.plugins), kind(.hooks)]
        let index = DiagnosticIndex(
            [
                issue("file", .settings, .problem, item: nil, affected: [.plugins]),
                issue("server", .mcp, .problem, item: "docs"),
            ], incomplete: [.settings, .plugins, .mcp])
        #expect(index.unexplained(in: kinds).map(\.id) == [.mcp])
        let explained = DiagnosticIndex([issue("target", .mcp, .unknown, item: "docs")], incomplete: [.mcp])
        #expect(explained.unexplained(in: kinds).isEmpty)
        #expect(DiagnosticIndex(incomplete: [.hooks]).unexplained(in: kinds).map(\.id) == [.hooks])
    }

    @Test func theOverviewPutsConfirmedProblemsFirst() {
        let index = DiagnosticIndex([
            issue("a", .mcp, .unknown, item: "a"), issue("b", .mcp, .problem, item: "b"), issue("c", .hooks, .problem, item: "c"),
        ])
        #expect(index.urgent(2).map(\.id) == ["b", "c"])
        #expect(index.urgent(5).map(\.id) == ["b", "c", "a"])
    }

    /// The hint for a kind.
    private func hint(_ kind: KindId, _ tool: ToolId = .claudeCode, project: String? = nil) -> EmptyHint {
        KindSections.empty(for: kind, tool: tool, setup: setup, project: project)
    }

    @Test func aToolPagePointsAtTheSetupsFolder() {
        #expect(hint(.skills) == .place("~/.claude/skills/<name>/SKILL.md"))
        #expect(hint(.settings) == .place("~/.claude/settings.json"))
    }

    @Test func aKeyInAFileIsNamedTogetherWithTheFile() {
        #expect(hint(.mcp) == .note(String(localized: "Write it under \("mcpServers") in \("~/.claude.json") and it shows here")))
        #expect(hint(.hooks) == .note(String(localized: "Write it under \("hooks") in \("~/.claude/settings.json") and it shows here")))
    }

    @Test func aProjectPagePointsInsideTheProject() {
        let project = "~/work/app"
        #expect(hint(.skills, project: project) == .place("~/work/app/.claude/skills/<name>/SKILL.md"))
        #expect(hint(.claudeMd, project: project) == .place("~/work/app/CLAUDE.md"))
        #expect(hint(.settings, project: project) == .place("~/work/app/.claude/settings.json"))
        #expect(hint(.codexSkills, .codex, project: project) == .place("~/work/app/.agents/skills/<name>/SKILL.md"))
    }

    @Test func kindsWithNoPlaceInAProjectKeepTheirOwnHint() {
        let project = "~/work/app"
        #expect(hint(.messaging, project: project) == hint(.messaging))
        #expect(hint(.codeIntelligence, project: project) == hint(.codeIntelligence))
    }
}

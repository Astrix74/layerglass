// Indexes diagnostics within a scope by kind, item and file. The sidebar, list and detail view share the results.

import Foundation

/// A diagnostic index for the current tool or project so the interface doesn't have to scan the full report for each
/// row.
struct DiagnosticIndex: Sendable {
    private(set) var attention: Set<KindId> = []
    /// Diagnostics in original order after deduplication by root cause. Health and Overview use them for consistent
    /// counts.
    let all: [ConfigurationDiagnostic]
    /// Kinds that couldn't be fully assessed and therefore have no exact total to report to the user.
    let incomplete: Set<KindId>
    /// Diagnostics specific to a single item.
    private(set) var items: [String: [ConfigurationDiagnostic]] = [:]
    /// Diagnostics for the file contents view and the Source files page.
    private(set) var files: [String: [ConfigurationDiagnostic]] = [:]
    /// File or dependency issues that need a separate explanation in the current kind.
    private(set) var categories: [KindId: [ConfigurationDiagnostic]] = [:]

    /// Distributes snapshot results to existing display locations when loading a setup or project.
    init(_ diagnostics: [ConfigurationDiagnostic] = [], incomplete: [KindId] = []) {
        self.incomplete = Set(incomplete)
        all = diagnostics
        for diagnostic in diagnostics {
            let kinds = [diagnostic.kind] + diagnostic.affected
            if diagnostic.state == .problem { attention.formUnion(kinds) }
            if let item = diagnostic.source.item {
                items[item, default: []].append(diagnostic)
            } else {
                categories[diagnostic.kind, default: []].append(diagnostic)
            }
            for category in diagnostic.affected { categories[category, default: []].append(diagnostic) }
            for file in Set([diagnostic.source.file] + diagnostic.aliases + diagnostic.related.map(\.file)) {
                files[file, default: []].append(diagnostic)
            }
        }
    }

    /// Returns kinds whose checks are incomplete for reasons the listed issues don't explain. An unreadable file or an
    /// existing "Unable to confirm" diagnostic already explains the gap.
    func unexplained(in kinds: [Kind]) -> [Kind] {
        let explained = Set(all.filter { $0.state != .problem || $0.source.item == nil }.flatMap { [$0.kind] + $0.affected })
        return kinds.filter { incomplete.contains($0.id) && !explained.contains($0.id) }
    }

    /// Returns the most urgent issues, with confirmed problems ahead of those that can't be confirmed.
    func urgent(_ limit: Int) -> [ConfigurationDiagnostic] {
        Array((all.filter { $0.state == .problem } + all.filter { $0.state != .problem }).prefix(limit))
    }

    /// Picks one reason per list row, giving confirmed problems priority.
    func first(_ issues: [ConfigurationDiagnostic]?) -> ConfigurationDiagnostic? {
        issues?.first(where: { $0.state == .problem }) ?? issues?.first
    }
}

extension ConfigurationModel {
    /// Details and lists use the same diagnostics for the current tool. Without a selected tool, the index is empty.
    var currentDiagnostics: DiagnosticIndex {
        currentTool.map { diagnostics(for: $0) } ?? DiagnosticIndex()
    }

    /// Gets diagnostics only for the tool used by the current project or the setup selected on the tool page.
    func diagnostics(for tool: ToolId) -> DiagnosticIndex {
        if let id = projectID {
            guard let data = projectData(for: id), data.tool == tool else { return DiagnosticIndex() }
            return data.diagnostics
        }
        return currentSidebar?.diagnostics[tool] ?? DiagnosticIndex()
    }
}

extension ConfigurationDiagnostic {
    /// Returns all declaration lines associated with the issue in this file. A location that is both a primary and a
    /// related source gets just one notice.
    func lines(in file: String) -> Set<UInt32> {
        var lines = Set(related.filter { $0.file == file }.compactMap { $0.lines?.from })
        if source.file == file || aliases.contains(file), let line = source.lines?.from { lines.insert(line) }
        return lines
    }
}

// Determines the scopes available for a suggestion and whether selecting one requires the tool to draft a proposal. The
// interface and tests share this decision logic.
import Foundation

/// A scope available on the card.
struct ScopeChoice: Equatable, Identifiable {
    /// The source of the proposed change for this scope.
    enum Source { case shown, earlier, tool }

    let scope: DraftScope
    let name: String
    let source: Source
    var id: DraftScope { scope }
}

extension DraftScope {
    var reach: Reach {
        switch self {
        case .global: .global
        case .project: .project
        }
    }
}

extension Suggestion {
    /// The scope of the proposal currently on display.
    func scope(for reach: Reach) -> DraftScope {
        switch reach {
        case .global: .global
        case .project: project.map { .project(id: $0.id) } ?? .global
        }
    }

    /// Lists available scopes with projects first. Always includes the current proposal. Other projects require a quote
    /// from the user and must still be available in this window. When `drafting` is false, omits choices that require
    /// the tool to draft a proposal.
    func scopes(in projects: [ProjectRow], drafting: Bool) -> [ScopeChoice] {
        var seen = Set<String>()
        let available = Set(projects.map(\.id))
        let own = projectFiles.isEmpty ? nil : project
        let quoted = quotes.compactMap(\.session.project).filter { available.contains($0.id) }
        var choices = ([own].compactMap(\.self) + quoted).filter { seen.insert($0.id).inserted }.map { entry in
            ScopeChoice(
                scope: .project(id: entry.id), name: entry.title(in: projects),
                source: entry.id == own?.id
                    ? .shown : drafts.contains { !$0.projectFiles.isEmpty && $0.project?.id == entry.id } ? .earlier : .tool)
        }
        // The backend won't allow a switch to global scope if the review never proposed a global change.
        if !globalFiles.isEmpty || drafts.first?.globalFiles.isEmpty == false {
            choices.append(
                ScopeChoice(
                    scope: .global, name: destination(.global, in: projects), source: globalFiles.isEmpty ? .earlier : .shown))
        }
        return choices.filter { drafting || $0.source != .tool }
    }

    /// The turn still awaiting an answer. Until it arrives, users can't accept, edit, or send another message.
    var openTurn: DialogueTurn? {
        guard let turn = turns.last else { return nil }
        switch turn.status {
        case .queued, .running: return turn
        case .answered, .failed: return nil
        }
    }

    /// Orders the conversation and current draft chronologically, placing a new draft after the message that prompted
    /// it.
    enum Moment: Hashable {
        case turn(UInt32)
        case draft
    }

    /// The conversation to display. When a reply fails and the same message is resent unchanged, keeps only the last
    /// attempt.
    var conversation: [DialogueTurn] {
        turns.enumerated().filter { index, turn in
            guard case .failed = turn.status, index + 1 < turns.count else { return true }
            let next = turns[index + 1]
            return next.message != turn.message || next.scope != turn.scope
        }.map(\.element)
    }

    /// Lists only the last `recent` turns, or all turns if the argument is `nil`.
    func timeline(recent: Int?) -> [Moment] {
        let turns = conversation
        let made = drafts.last?.created ?? .min
        let place = turns.lastIndex { $0.sent <= made }.map { $0 + 1 } ?? 0
        let first = recent.map { max(0, turns.count - $0) } ?? 0
        let numbers = turns.map { Moment.turn($0.number) }
        return Array(numbers[min(first, place)..<place]) + [.draft] + Array(numbers[max(first, place)...])
    }
}

/// The proposal being edited in place. Keeps the version from the start of editing so the backend can reject a save if
/// the draft has since changed elsewhere. The user's text stays intact.
struct DraftEdit: Equatable {
    let revision: UInt32
    let reach: Reach
    let files: [PlannedFile]
    /// One entry per file, with `nil` for removed files.
    var texts: [String?]

    init(_ item: Suggestion, reach: Reach) {
        revision = item.revision
        self.reach = reach
        files = item.files(for: reach)
        texts = files.map(\.change)
    }

    /// Requires at least one file, a proposed change for every remaining file, and a draft that differs from the
    /// original.
    var canSave: Bool {
        let kept = texts.compactMap(\.self)
        return !kept.isEmpty && texts != files.map(\.change)
            && kept.allSatisfy { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    /// Prevents removal of the last file.
    var canRemove: Bool { texts.count { $0 != nil } > 1 }
}

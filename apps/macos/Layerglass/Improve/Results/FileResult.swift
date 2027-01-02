// Each file's original changes for a suggestion and any later edits discovered during undo.
import SwiftUI

extension UndoState {
    /// Omits redundant explanations when undo is available as usual. Shows conflicts only after the user clicks Undo.
    var explanation: String? {
        switch self {
        case .ready: nil
        case .conflict:
            String(localized: "This file may have been edited again, so this change can’t be undone on its own.")
        case .unavailable(let detail): String(localized: "Couldn’t read the file: \(detail)")
        case .noBackup:
            String(localized: "This file wasn’t backed up before it changed, so Layerglass can’t show or undo the change.")
        case .alreadyBack: String(localized: "This file already matches the original.")
        }
    }
}

/// Shows each path once. If undo encounters a conflict, shows the diff between the current file and its contents before
/// acceptance.
struct ResultFile: Identifiable, Sendable {
    let file: ChangedFile
    let diff: ReadyDiff
    let blocked: Bool
    var id: String { file.path }

    /// Builds the diff in the background because it can span several MB.
    init(_ file: ChangedFile, blocked: Bool = false) {
        self.file = file
        self.blocked = blocked
        diff = ReadyDiff(file.diff)
    }

    /// Uses only the full conflict list from this undo attempt, which may include files missing from the previous list.
    static func merge(_ files: [ResultFile], conflicts: [ResultFile]) -> [ResultFile] {
        let paths = Set(conflicts.map(\.id))
        return (files.filter { !paths.contains($0.id) } + conflicts).sorted { $0.id < $1.id }
    }
}

/// The outcome of undo. If a decision is needed, includes the files seen on this attempt and their confirmation token.
enum Undone: Sendable {
    case returned(String)
    case blocked(Blocked)

    /// The `safe` flag indicates that some files other than those in conflict can be restored directly.
    struct Blocked: Sendable {
        let files: [ResultFile]
        let seen: String
        let safe: Bool
    }

    init(_ result: UndoResult) {
        self =
            switch result {
            case .reopened(let suggestion): .returned(suggestion)
            case .conflicts(let found):
                .blocked(.init(files: found.files.map { ResultFile($0, blocked: true) }, seen: found.seen, safe: found.safe > 0))
            }
    }
}

/// A file's path, counts of added and removed lines, and diff.
struct FileResult: View {
    let row: ResultFile

    var body: some View {
        let file = row.file
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                Image(systemName: "doc.text").foregroundStyle(.secondary).accessibilityHidden(true)
                Text(verbatim: file.path).textSelection(.enabled)
                Spacer(minLength: Layout.rowSpacing)
                LineChange(added: file.added, removed: file.removed)
            }
            if let explanation {
                if row.blocked {
                    Label {
                        Text(verbatim: explanation)
                    } icon: {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    }
                } else {
                    Text(verbatim: explanation).foregroundStyle(.supportingText)
                }
            }
            if !file.diff.isEmpty {
                LazyVStack(alignment: .leading, spacing: 0) { DiffText(text: file.diff, ready: row.diff, fill: .page) }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel(Text(verbatim: file.path))
            }
        }
    }

    /// Explains conflicts only after the user clicks Undo. Otherwise, explains a diff only when it includes changes
    /// from outside this attempt.
    private var explanation: String? {
        switch row.file.undo {
        case .ready, .conflict:
            if row.blocked { return row.file.undo.explanation }
            return row.file.ours ? nil : String(localized: "Some of these differences may not come from this change.")
        case .unavailable, .noBackup, .alreadyBack: return row.file.undo.explanation
        }
    }
}

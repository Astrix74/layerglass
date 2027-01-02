// Read from disk only when a result expands. After a failure, check for changes already written so returning the item
// to Suggestions doesn't lose backups.
import SwiftUI

/// Offers either Undo or Return to suggestions, never both. Rejected suggestions can return immediately. Applied or
/// failed suggestions must wait for the file list.
enum ResultAction {
    case undo, reopen

    /// Files without backups still appear in the diff but cannot by themselves make Undo available.
    static func available(_ status: SuggestionStatus, files: [ChangedFile]?) -> Self? {
        switch status {
        case .open, .changing: return nil
        case .rejected: return .reopen
        case .changed, .failed:
            guard let files else { return nil }
            // If files already match the originals, there's nothing to write. Applied items still go back to
            // Suggestions through Undo.
            if files.isEmpty { if case .failed = status { return .reopen } else { return .undo } }
            return files.contains { file in
                switch file.undo {
                case .ready, .alreadyBack, .conflict: true
                case .noBackup, .unavailable: false
                }
            } ? .undo : nil
        }
    }
}

/// Describes what remains on disk after a failed attempt. Files changed and then restored during this attempt don't
/// count, so the message describes only the current state.
enum LeftBehind {
    case nothing, thisTime, earlier, both

    /// `changed` lists files verified as changed on this attempt. `known` is false for older records without that list.
    /// Attribute remaining differences outside the list to earlier attempts only if the list is known and each of those
    /// files still matches the verified edit and has a backup. Otherwise return `nil` so each file can explain the
    /// uncertainty.
    init?(changed: [String], known: Bool, files: [ChangedFile]) {
        let others = files.filter { !changed.contains($0.path) }
        if files.isEmpty {
            self = .nothing
        } else if others.isEmpty {
            self = .thisTime
        } else if known, others.allSatisfy({ $0.ours && $0.undo != .noBackup }) {
            self = changed.isEmpty ? .earlier : .both
        } else {
            return nil
        }
    }

    var text: String {
        switch self {
        case .nothing: String(localized: "No changes were left behind.")
        case .thisTime: String(localized: "These files were changed before it stopped.")
        case .earlier: String(localized: "These changes are from an earlier attempt.")
        case .both: String(localized: "Some of these changes are from an earlier attempt.")
        }
    }
}

/// Shows progress during an edit, the reason for failure, a rejected suggestion, or a completed change.
struct ResultDetails: View {
    let item: Suggestion
    @Environment(ImproveModel.self) private var model
    /// Triggers a fresh read of the files after a retry or a partial undo.
    private struct Version: Equatable {
        let updated: Int64
        let revision: UInt32
    }

    @State private var result: Result<[ResultFile], any Error>?
    @State private var blocked: Undone.Blocked?

    private var action: ReviewAction { .suggestion(item.id) }
    /// Returns `nil` while the read is incomplete or if it failed.
    private var files: [ResultFile]? { try? result?.get() }

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            switch item.status {
            case .open: EmptyView()
            case .changing(let step):
                HStack {
                    Text(verbatim: step?.text ?? String(localized: "Preparing…")).lineLimit(2).truncationMode(.middle)
                    Spacer(minLength: Layout.headerGap)
                    Button("Cancel") {
                        model.reviews.perform(action) { [id = item.id] improve, _ in improve.stopChange(suggestion: id) }
                    }.accessibilityIdentifier("result:cancel")
                }
                .revealedByFocus()
            case .changed(let note, _, _):
                VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                    SectionLabel(text: "What changed")
                    if !note.isEmpty { Text(verbatim: note).textSelection(.enabled) }
                    if let files, files.isEmpty {
                        Text("The files already match what they were before this change.").foregroundStyle(.supportingText)
                    }
                    changes.padding(.top, Layout.tightSpacing)
                }
                SuggestionReason(item: item)
                if let found = model.reviews.state?.followUp(of: item.id) { FollowUpDetails(found: found) }
                SuggestionQuotes(item: item)
                actions
            case .failed(let reason, let detail, let changed, let known):
                VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                    FailureText(failure: ReviewFailure(reason: reason, detail: detail, tool: item.tool, changing: true))
                    if let files, let left = LeftBehind(changed: changed, known: known, files: files.map(\.file)) {
                        Text(verbatim: left.text).foregroundStyle(.supportingText)
                    }
                }
                changes
                SuggestionReason(item: item)
                SuggestionQuotes(item: item)
                // The original plan is still useful when no changes remain.
                if let files, files.isEmpty { PlannedFiles(item: item, reach: item.reach) }
                actions
            case .rejected:
                SuggestionDetails(item: item, reach: item.decidedReach)
                actions
            }
            if let error = model.reviews.errors[action] {
                Text(verbatim: error)
            }
        }
        .controlSize(.large)
        .disabled(model.reviews.isWorking(action))
        // Hide the previous files until the new ones load.
        .task(id: Version(updated: item.updated, revision: item.revision)) {
            result = nil
            blocked = nil
            switch item.status {
            case .changed, .failed: result = await model.reviews.changes(for: item.id)
            case .open, .changing, .rejected: break
            }
        }
    }

    /// Shows each file's current diff. Takes no space when there are no changes.
    @ViewBuilder private var changes: some View {
        switch result {
        case nil: ProgressView().controlSize(.small)
        case .success(let files):
            let rows = ResultFile.merge(files, conflicts: blocked?.files ?? [])
            if !rows.isEmpty {
                VStack(alignment: .leading, spacing: Layout.cardPadding) {
                    ForEach(rows) { FileResult(row: $0) }
                }
            }
        case .failure(let error): Text(verbatim: reviewError(error, tool: item.tool)).foregroundStyle(.supportingText)
        }
    }

    /// Confirms only the versions shown in this window. If anything changes again, the backend returns a new complete
    /// set of conflicts.
    private func resolution(_ blocked: Undone.Blocked) -> some View {
        VStack(alignment: .trailing, spacing: Layout.rowSpacing) {
            // Long diffs can scroll the file notes out of view. Explain the consequences of each choice above the
            // buttons.
            Group {
                Text(
                    "Restoring returns the conflicting files to how they were before this change. Later edits are lost, including any not shown here."
                )
                if blocked.safe {
                    Text("If you undo only the other files, you can’t restore the conflicting files from this backup later.")
                }
            }
            .foregroundStyle(.supportingText)
            .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Layout.headerGap) {
                Spacer(minLength: 0)
                Button("Cancel") { self.blocked = nil }
                    .accessibilityIdentifier("result:conflict:cancel")
                if blocked.safe {
                    Button("Undo the other files only") { undo(.keep(seen: blocked.seen)) }
                        .accessibilityIdentifier("result:conflict:keep")
                }
                Button("Restore to before this change", role: .destructive) { undo(.restore(seen: blocked.seen)) }
                    .accessibilityIdentifier("result:conflict:restore")
            }
        }
        .revealedByFocus()
        // Inserting conflict diffs above this row can push it out of view.
        .revealedOnArrival(of: blocked.seen)
    }

    /// Retries with the previously selected scope. If partial changes remain, only undo can return the item to
    /// Suggestions.
    @ViewBuilder private var actions: some View {
        if let blocked {
            resolution(blocked)
        } else {
            HStack(spacing: Layout.headerGap) {
                Spacer()
                if case .failed = item.status {
                    Button("Retry") { model.accept(item, reach: item.reach) }
                        .accessibilityIdentifier("result:retry")
                }
                switch ResultAction.available(item.status, files: files?.map(\.file)) {
                case .reopen:
                    Button("Return to suggestions") {
                        model.handle(item) { [id = item.id] improve in
                            try improve.reopen(suggestion: id)
                        } done: {
                            model.visits.replace(item.id, with: $0)
                            return true
                        }
                    }.accessibilityIdentifier("result:restore")
                case .undo:
                    Button("Undo") { undo(.ask) }.accessibilityIdentifier("result:undo")
                case nil: EmptyView()
                }
            }
            .revealedByFocus()
        }
    }

    /// Files can change again during confirmation, so the files and their confirmation token must be replaced together.
    private func undo(_ choice: Conflicts) {
        model.handle(item) { [id = item.id] improve in
            Undone(try improve.undo(suggestion: id, conflicts: choice))
        } done: { undone in
            guard case .returned(let kept) = undone else { return false }
            model.visits.replace(item.id, with: kept)
            return true
        } success: { undone in
            if case .blocked(let found) = undone { blocked = found }
        }
    }
}

extension WindowReviews {
    /// Reads from disk off the main thread. Discards the result if the user switches scopes or leaves while the details
    /// are expanding.
    func changes(for id: String) async -> Result<[ResultFile], any Error>? {
        guard let improve = center.improve else { return nil }
        let result = await Task.detached(priority: .userInitiated) {
            Result { try improve.changes(suggestion: id).map { ResultFile($0) } }
        }.value
        guard !Task.isCancelled, center.improve === improve else { return nil }
        return result
    }
}

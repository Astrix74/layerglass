// A suggestion card shared by Suggestions and Results. Its content changes in place after the suggestion is handled.
import SwiftUI

/// When a button changes actions in the same position, waits for the system double-click interval before accepting
/// another action.
@MainActor @Observable
final class SuggestionClickGuard {
    private(set) var settling = false
    @ObservationIgnored private var wait: Task<Void, Never>?

    /// Starts timing from the most recent switch so an earlier wait can't enable the new button too soon.
    func settle() {
        wait?.cancel()
        settling = true
        wait = Task {
            try? await Task.sleep(for: .seconds(NSEvent.doubleClickInterval))
            if !Task.isCancelled { settling = false }
        }
    }
}

/// Shows the title, a brief description, and the target scope when collapsed. When expanded, shows the suggestion or
/// result according to its status.
struct SuggestionCard: View {
    let item: Suggestion
    let page: ImproveSection
    @Binding var edit: DraftEdit?
    @State private var clicks = SuggestionClickGuard()
    @Environment(ImproveModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var expanded: Bool { model.place.suggestion == item.id }
    /// Shows the selected scope while a decision is pending. Afterward, shows the scope chosen at acceptance.
    private var reach: Reach {
        item.status == .open ? model.reach(of: item) : item.decidedReach
    }

    var body: some View {
        Card {
            Button {
                Motion.moving(reduce: reduceMotion) { model.expand(expanded ? nil : item.id) }
            } label: {
                CardRow { heading }.contentShape(Rectangle())
            }
            .buttonStyle(.plain).clickableRow()
            .accessibilityElement(children: .combine)
            .accessibilityValue(expanded ? Text("Expanded") : Text("Collapsed"))
            .accessibilityIdentifier("\(page == .results ? "result" : "suggestion"):\(item.title)")
            if expanded {
                Group {
                    if item.status == .open {
                        OpenSuggestion(item: item, reach: reach, edit: $edit)
                    } else {
                        ResultDetails(item: item).id(item.updated)
                    }
                }
                .padding(.leading, Layout.cardPadding + Layout.disclosureWidth + Layout.rowSpacing)
                .padding(.trailing, Layout.cardPadding)
                .padding(.vertical, Layout.cardRowPadding)
                .frame(maxWidth: .infinity, alignment: .leading)
                .allowsHitTesting(!clicks.settling)
                .transition(Motion.rowInOut)
            }
        }
        .animation(reduceMotion ? nil : Motion.move, value: item.status.label)
        .onChange(of: item.status.label) { clicks.settle() }
    }

    /// Shows progress in the heading whenever the discussion isn't visible.
    private var answering: Bool { model.place.look.discussion != item.id && item.openTurn != nil }

    /// Describes the issue on the second line and replaces it with the outcome once the suggestion is handled.
    private var heading: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            DisclosureArrow(open: expanded)
            if item.status != .open {
                // If the description starts with the status, keep VoiceOver from announcing it twice.
                StatusIcon(status: item.status).accessibilityHidden(true, isEnabled: note.hasPrefix(item.status.label))
            } else if answering {
                ProgressView().controlSize(.small).frame(width: Layout.sidebarBadgeSize).accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(verbatim: item.title).font(.headline).fixedSize(horizontal: false, vertical: true)
                Text(verbatim: note).font(.callout).foregroundStyle(.supportingText).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: Layout.rowSpacing)
            if item.status == .open, let found = model.reviews.mark(of: item.id) {
                SessionTag(text: found.label, tint: .accentColor)
            }
            if let effect = model.reviews.state?.followUp(of: item.id)?.effect {
                SessionTag(text: effect.label, tint: effect.tint)
            }
            // The expanded card shows the scope beside the decision buttons.
            if item.status != .open || !expanded {
                SessionTag(text: item.destination(reach, in: model.inventory.projects))
            }
            if item.status != .open {
                Text(Date(milliseconds: item.updated), format: .dateTime.month().day().hour().minute())
                    .font(.callout.monospacedDigit()).foregroundStyle(.supportingText).fixedSize()
            }
        }
    }

    /// Shows the reason and evidence while awaiting a decision, giving priority to an answer in progress. Then shows
    /// the current step, the files actually changed, or why the change failed. When expanded, shows the step and reason
    /// below.
    private var note: String {
        switch item.status {
        case .open where answering: String(localized: "\(item.tool.name) is answering…")
        case .open: "\(item.cause.label) · \(String(localized: "From \(item.sessions.count) sessions"))"
        case .changing(let step): expanded ? item.status.label : step?.text ?? item.status.label
        case .changed(_, let files, _):
            [item.status.label, Self.list(files)].compactMap(\.self).joined(separator: " · ")
        case .failed(let reason, let detail, let files, _):
            [
                item.status.label,
                Self.list(files)
                    ?? (expanded || item.status.stopped
                        ? nil : ReviewFailure(reason: reason, detail: detail, tool: item.tool, changing: true).message),
            ].compactMap(\.self).joined(separator: " · ")
        case .rejected: item.status.label
        }
    }

    /// Shows paths for one or two files. For more, shows only the count until expansion reveals each path. Omits this
    /// for older records without a file list.
    private static func list(_ paths: [String]) -> String? {
        guard !paths.isEmpty else { return nil }
        guard paths.count <= 2 else { return String(localized: "\(paths.count) files") }
        return paths.formatted(.list(type: .and, width: .narrow))
    }
}

/// Uses the status color only for the icon.
struct StatusIcon: View {
    let status: SuggestionStatus

    var body: some View {
        Group {
            switch status {
            case .open: EmptyView()
            case .changing: ProgressView().controlSize(.small)
            case .changed: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            case .failed where status.stopped: Image(systemName: "stop.circle.fill").foregroundStyle(.gray)
            case .failed: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            case .rejected: Image(systemName: "xmark.circle.fill").foregroundStyle(.gray)
            }
        }
        .frame(width: Layout.sidebarBadgeSize)
        .accessibilityLabel(Text(verbatim: status.label))
    }
}

/// Shows the evidence and the current proposal above the decision buttons.
private struct OpenSuggestion: View {
    let item: Suggestion
    let reach: Reach
    @Binding var edit: DraftEdit?
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let action = ReviewAction.suggestion(item.id)
        let busy = item.openTurn != nil || model.reviews.isWorking(.dialogue(item.id))
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            if model.place.look.merged.contains(item.id) {
                Text("This was combined with another suggestion about the same thing.").foregroundStyle(.supportingText)
            }
            SuggestionReason(item: item)
            SuggestionQuotes(item: item)
            CurrentDraft(item: item, reach: reach, busy: busy, edit: $edit)
            if let problem = draftProblem ?? model.reviews.errors[action] {
                Text(verbatim: problem).accessibilityIdentifier("suggestion:error")
            }
            decision.disabled(busy || edit != nil)
        }
        .disabled(model.reviews.isWorking(action))
    }

    /// Why the last message or change to the draft failed. An open discussion can cover the card, so the reason appears
    /// there instead, except for a draft being edited on the card.
    private var draftProblem: String? {
        let discussing = model.place.look.discussion == item.id && edit == nil
        return discussing ? nil : model.reviews.errors[.dialogue(item.id)]
    }

    private var decision: some View {
        HStack(spacing: Layout.headerGap) {
            Group {
                switch reach {
                case .project: Text("Only affects \(item.destination(.project, in: model.inventory.projects))")
                case .global: Text("Affects all \(item.tool.name) projects")
                }
            }
            .font(.callout).foregroundStyle(.supportingText)
            Spacer(minLength: 0)
            Button("Reject") {
                model.handle(item) { [id = item.id, revision = item.revision, reach] improve in
                    try improve.reject(suggestion: id, revision: revision, reach: reach)
                }
            }
            .accessibilityIdentifier("suggestion:reject")
            Button("Accept") { model.accept(item, reach: reach) }
                .buttonStyle(.borderedProminent).accessibilityIdentifier("suggestion:accept")
        }
        .controlSize(.large)
        .revealedByFocus()
    }
}

extension ImproveModel {
    /// Uses authorization from the window's current scan for both initial acceptance and retries after failure.
    func accept(_ item: Suggestion, reach: Reach) {
        guard let snapshot, !item.files(for: reach).isEmpty else { return }
        handle(item) { improve in try improve.accept(snapshot: snapshot, suggestion: item, reach: reach) }
    }

    /// Handles a suggestion on the current page. Keeps a handled suggestion in place until the user leaves the page.
    /// Calls `done` to determine whether it was actually handled even if the window has moved elsewhere. Calls
    /// `success` only if the window still shows this scope. Releases the position if the action failed.
    func handle<Value: Sendable>(
        _ item: Suggestion, work: @escaping @Sendable (Improve) throws -> Value,
        done: @escaping (Value) -> Bool = { _ in true }, success: @escaping (Value) -> Void = { _ in }
    ) {
        let started = reviews.perform(.suggestion(item.id)) { improve, _ in
            try work(improve)
        } finished: { [visits] result in
            visits.finish(item.id, handled: (try? result.get()).map(done) == true)
        } success: {
            success($0)
        }
        if started { look { $0.handle(item.id) } }
    }
}

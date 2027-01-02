// Review progress, retry, and dismissal controls stay on Suggestions. The timer updates only the row for the running
// review.
import SwiftUI

/// The status of one review and the actions available for it.
struct ReviewProgress: View {
    let run: ReviewRun
    @Environment(ImproveModel.self) private var model

    var body: some View {
        if let message = RunMessage(run) {
            let action = ReviewAction.run(run.id)
            Card {
                CardRow {
                    HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                        icon(message).frame(width: Layout.disclosureWidth).accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: Layout.tightSpacing) { words(message, action) }
                        Spacer(minLength: Layout.headerGap)
                        HStack(spacing: Layout.headerGap) { actions(message) }.revealedByFocus()
                    }
                    .disabled(model.reviews.isWorking(action) || model.reviews.isWorking(.dismiss(run.id)))
                }
            }
            .padding(.bottom, Layout.headerGap)
        }
    }

    /// Distinguishes the three states with icons so users can tell them apart without reading all the text.
    @ViewBuilder private func icon(_ message: RunMessage) -> some View {
        switch message {
        case .progress: ProgressView().controlSize(.small)
        case .failure: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
        case .nothing: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        }
    }

    /// Identifies the review on the first line and shows the current activity or the reason it didn't finish below.
    @ViewBuilder private func words(_ message: RunMessage, _ action: ReviewAction) -> some View {
        switch message {
        case .progress(let title, let step):
            Text(verbatim: title).font(.headline).accessibilityIdentifier("review:progress")
            batch
            Text(verbatim: step ?? String(localized: "Preparing…"))
                .font(.callout).foregroundStyle(.supportingText).lineLimit(1).truncationMode(.middle)
        case .failure(let title, let failure):
            Text(verbatim: title).font(.headline)
            batch
            FailureText(failure: failure)
            if let error = model.reviews.errors[action] { Text(verbatim: error).foregroundStyle(.supportingText) }
        case .nothing(let text):
            Text(verbatim: text).font(.headline)
            batch
        }
    }

    /// Identifies the sessions in the review. Hovering shows all titles because they won't fit on one line.
    private var batch: some View {
        Text(verbatim: run.batch)
            .font(.callout).foregroundStyle(.supportingText).lineLimit(1).truncationMode(.middle)
            .help(Text(verbatim: run.titles))
    }

    /// Allows cancellation while running and retries after a failure. Completed reviews can only be dismissed.
    @ViewBuilder private func actions(_ message: RunMessage) -> some View {
        switch message {
        case .progress:
            TimelineView(.periodic(from: .now, by: 1)) { context in
                let elapsed = max(0, context.date.timeIntervalSince(Date(milliseconds: run.started)))
                Text(verbatim: durationText(UInt64(elapsed) * 1000)).font(.callout.monospacedDigit()).foregroundStyle(.supportingText)
            }
            // For a review started from the list, wait until the selected sessions are recorded before allowing
            // cancellation. Otherwise, the selection can't be restored.
            Button("Cancel") { model.cancel(run) }
                .disabled(model.reviews.isWorking(.review(nil)) && !model.visits.hasSent(run.id, in: run.place))
                .accessibilityIdentifier("review:cancel")
        case .failure:
            Button("Retry") { model.retry(run) }
                .disabled(!model.readyToRetry)
                .accessibilityLabel("Retry \(run.batch)")
                .accessibilityIdentifier("review:retry")
            close
        case .nothing:
            close
        }
    }

    /// Dismisses a completion or failure notice.
    private var close: some View {
        Button("Dismiss", systemImage: "xmark") {
            model.reviews.perform(.dismiss(run.id)) { [id = run.id] improve, _ in improve.dismiss(run: id) }
        }
        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Dismiss")
        .accessibilityLabel("Dismiss \(run.batch)").accessibilityIdentifier("review:dismiss")
    }
}

extension ImproveModel {
    /// On retry, the backend reads sessions again in the original scope. This works even if the window couldn't load
    /// its own list.
    var readyToRetry: Bool { !reviewBusy && reviews.state != nil && snapshot != nil }

    /// The backend uses the original review ID to recover the time range and sessions. It removes the old record only
    /// after registering the new task successfully.
    func retry(_ run: ReviewRun) {
        guard readyToRetry, let snapshot else { return }
        reviews.perform(.run(run.id)) { [id = run.id] improve, _ in
            _ = try improve.retry(snapshot: snapshot, run: id)
        }
    }
}

// Whether the same issue has recurred since the suggestion was applied.
import SwiftUI

/// An outcome is available only after a review of new sessions following the change.
enum ChangeEffect: CaseIterable {
    case gone, again

    var label: String {
        switch self {
        case .gone: String(localized: "Hasn’t come up again")
        case .again: String(localized: "Came up again")
        }
    }

    var tint: Color {
        switch self {
        case .gone: .green
        case .again: .orange
        }
    }
}

extension FollowUp {
    /// Returns `nil` until new sessions have been reviewed.
    var effect: ChangeEffect? {
        if !quotes.isEmpty { return .again }
        return sessions > 0 ? .gone : nil
    }
}

extension ReviewState {
    /// Returns follow-up information only for applied suggestions.
    func followUp(of suggestion: String) -> FollowUp? { followUps.first { $0.suggestion == suggestion } }

    /// Summarizes the effects of applied suggestions, for example "Since these changes: Hasn't come up again 3 · Came
    /// up again 1 · Too early to tell 1". Returns `nil` if no suggestions have been applied.
    var effects: String? {
        guard !followUps.isEmpty else { return nil }
        let counts = Dictionary(grouping: followUps, by: \.effect).mapValues(\.count)
        let known = ChangeEffect.allCases.compactMap { effect in counts[effect].map { "\(effect.label) \($0.formatted())" } }
        let waiting = counts[nil].map { "\(String(localized: "Too early to tell")) \($0.formatted())" }
        return String(localized: "Since these changes: \((known + [waiting].compactMap(\.self)).joined(separator: " · "))")
    }
}

/// Shows the outcome first, then quotes mentioning the issue again, followed by the new suggestion prompted by the
/// recurrence.
struct FollowUpDetails: View {
    let found: FollowUp
    @Environment(ImproveModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            SectionLabel(text: "Since this change")
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                switch found.effect {
                case .gone: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).accessibilityHidden(true)
                case .again: Image(systemName: "arrow.counterclockwise.circle.fill").foregroundStyle(.orange).accessibilityHidden(true)
                case nil: EmptyView()
                }
                switch found.effect {
                case .gone: Text("This hasn’t come up in the \(found.sessions) sessions reviewed since.")
                case .again: Text("This came up again in the \(found.sessions) sessions reviewed since.")
                case nil: Text("Review a newer session to see whether this comes up again.")
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("result:follow-up")
            if !found.quotes.isEmpty {
                QuoteList(quotes: found.quotes, owner: "after:\(found.suggestion)", identifier: "result:again")
            }
            if let next = found.again {
                Button {
                    model.show(next)
                } label: {
                    Text(next.open ? "View the new suggestion" : "View how it was handled")
                }
                .textAction().font(.callout)
                .accessibilityIdentifier("result:again:suggestion")
            }
        }
    }
}

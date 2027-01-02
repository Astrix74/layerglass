// A session and all suggestions that mention it. When evidence refers to another project, users can open that project's
// session directly.
import SwiftUI

extension Suggestion {
    /// Lists each session once in the order it appears in the evidence.
    var sessions: [ReviewedSession] {
        var seen = Set<String>()
        return quotes.compactMap { seen.insert($0.session.id).inserted ? $0.session : nil }
    }
}

extension SuggestionStatus {
    /// An edit stopped by the user doesn't count as an error.
    var stopped: Bool { if case .failed(.cancelled, _, _, _) = self { true } else { false } }

    /// Related suggestions and Results use the same status label.
    var label: String {
        switch self {
        case .open: String(localized: "Pending")
        case .changing: String(localized: "Making changes")
        case .changed: ResultKind.changed.title
        case .failed where stopped: String(localized: "Stopped")
        case .failed: ResultKind.failed.title
        case .rejected: ResultKind.rejected.title
        }
    }
}

extension ImproveModel {
    /// Fetches the list again in the scope of the evidence because another session may belong to a different project.
    func openSource(_ source: ReviewedSession, turn: UInt32? = nil) {
        if place.project != nil, source.project?.id != place.project {
            go(to: Place(tool: place.tool, project: source.project?.id, session: source.id, turn: turn))
        } else {
            open(source.id, turn: turn)
        }
    }
}

/// Clicking a suggestion opens the page where it's handled. Other sessions cited by the suggestion appear below it.
struct RelatedSuggestions: View {
    let session: String
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let related = model.reviews.state?.suggestions.filter { $0.quotes.contains { $0.session.id == session } } ?? []
        if !related.isEmpty {
            Card {
                Text("Related suggestions").font(.headline)
            } content: {
                ForEach(related, id: \.id) { item in
                    let others = item.sessions.filter { $0.id != session }
                    CardRow {
                        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                            Button {
                                model.show(item.status == .open ? .suggestions : .results, suggestion: item.id)
                            } label: {
                                HStack(spacing: Layout.rowSpacing) {
                                    Text(verbatim: item.title).fontWeight(.medium)
                                    Spacer(minLength: Layout.rowSpacing)
                                    Text(verbatim: item.status.label).font(.callout).foregroundStyle(.supportingText)
                                    ForwardArrow()
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("session:related:\(item.title)")
                            if !others.isEmpty {
                                HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                                    Text("Also from").foregroundStyle(.supportingText)
                                    VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                                        ForEach(others, id: \.id) { other in
                                            Button {
                                                model.openSource(other)
                                            } label: {
                                                Text(verbatim: sessionName(other.title)).lineLimit(1)
                                            }
                                            .textAction().accessibilityIdentifier("session:other:\(other.title)")
                                        }
                                    }
                                }
                                .font(.callout)
                            }
                        }
                    }
                    .clickableRow()
                }
            }
        }
    }
}

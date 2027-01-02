// Results appear in time order, with edits in progress first. Filters at the top show the count for each category and
// let users view one at a time.
import SwiftUI

/// The three categories of suggestions available as result filters.
enum ResultKind: String, CaseIterable {
    case changed, failed, rejected

    var title: String {
        switch self {
        case .changed: String(localized: "Changed")
        case .failed: String(localized: "Couldn’t change")
        case .rejected: String(localized: "Rejected")
        }
    }
}

extension SuggestionStatus {
    /// Excludes edits in progress from all three result counts.
    var resultKind: ResultKind? {
        switch self {
        case .open, .changing: nil
        case .changed: .changed
        case .failed: .failed
        case .rejected: .rejected
        }
    }
}

extension ReviewState {
    /// The backend sorts by most recent update. Moves edits in progress to the front and preserves time order within
    /// both groups.
    func results(_ filter: ResultKind?) -> [Suggestion] {
        if let filter { return suggestions.filter { $0.status.resultKind == filter } }
        var running: [Suggestion] = []
        var finished: [Suggestion] = []
        for item in suggestions {
            switch item.status {
            case .open: continue
            case .changing: running.append(item)
            case .changed, .failed, .rejected: finished.append(item)
            }
        }
        return running + finished
    }
}

/// Keeps a suggestion in place after undo or retry until the user changes filters or leaves the page.
struct ResultsPage: View {
    let width: CGFloat
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let reviews = model.reviews
        let look = model.place.look
        let items = look.arrange(reviews.state?.results(look.filter) ?? [], from: reviews.state?.suggestions ?? [])
        SuggestionScroll(page: .results, width: width, items: items) {
            ImproveHeading(page: .results) { EmptyView() }
                .padding(.bottom, Layout.cardPadding)
            if let problem = reviews.center.problem {
                Text(verbatim: problem)
            } else if let state = reviews.state {
                if state.results(nil).isEmpty, items.isEmpty {
                    ImproveNotice(
                        "No results yet", symbol: ImproveSection.results.symbol,
                        text: Text("Suggestions you accept or reject appear here, with what changed in each file."))
                } else {
                    VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                        filters(state)
                        if let effects = state.effects {
                            Text(verbatim: effects).font(.callout).foregroundStyle(.supportingText)
                                .accessibilityIdentifier("results:effects")
                        }
                    }
                    .padding(.bottom, Layout.cardPadding)
                    if items.isEmpty {
                        ImproveNotice("Nothing matches this filter", symbol: "line.3.horizontal.decrease.circle")
                    }
                }
            } else if model.setup != nil {
                ReadingProgress()
            } else {
                NoTools()
            }
        } footer: {
            EmptyView()
        }
        .onChange(of: model.listed(items), initial: true) { _, rows in
            if let rows { model.look { $0.list(rows.ids) } }
        }
    }

    /// Starts the list from the top and collapses the previously expanded suggestion when the category changes.
    private func filters(_ state: ReviewState) -> some View {
        let choice = Binding<ResultKind?>(
            get: { model.place.look.filter },
            set: { kind in
                model.look { $0.show(kind) }
                model.expand(nil)
            })
        return Picker("Show", selection: choice) {
            Text("All \(state.results(nil).count)").tag(ResultKind?.none)
            ForEach(ResultKind.allCases, id: \.self) { kind in
                Text(verbatim: "\(kind.title) \(state.results(kind).count.formatted())").tag(ResultKind?.some(kind))
            }
        }
        .segmentedTabs()
        .contentTransition(.numericText())
        .accessibilityIdentifier("results:filter")
    }
}

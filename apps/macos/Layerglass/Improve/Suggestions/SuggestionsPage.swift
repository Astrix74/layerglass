// The Suggestions page shows ongoing or incomplete reviews at the top and suggestions awaiting a decision below.
// Handled suggestions stay in place until the user leaves the page.
import SwiftUI

/// Collapses suggestions by default so users can scan the list. Expands a suggestion only when it's the sole item or
/// the user arrives from a session.
struct SuggestionsPage: View {
    let width: CGFloat
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let reviews = model.reviews
        let items = model.place.look.arrange(reviews.pending, from: reviews.state?.suggestions ?? [])
        SuggestionScroll(page: .suggestions, width: width, items: items) {
            ImproveHeading(page: .suggestions) { EmptyView() }
                .padding(.bottom, Layout.cardPadding)
            if let place = model.listing.source, let error = reviews.center.scheduleProblems[place] {
                Text(verbatim: error).padding(.bottom, Layout.headerGap)
            }
            if let problem = reviews.center.problem {
                Text(verbatim: problem)
            } else if let state = reviews.state {
                ForEach(state.runs, id: \.id) { run in ReviewProgress(run: run) }
                if items.isEmpty { empty(state) }
            } else if model.setup != nil {
                ReadingProgress()
            } else {
                NoTools()
            }
        } footer: {
            if let places = reviews.state?.elsewhere { PendingElsewhereCard(places: places) }
        }
        .onChange(of: model.listed(items), initial: true) { _, rows in
            guard let rows else { return }
            model.look { $0.list(rows.ids) }
            var single: String?
            model.look { single = $0.introduce(rows.ids) }
            if model.place.suggestion == nil, let single { model.expand(single) }
        }
    }

    /// Explains what to do next when a review is running, no reviews have run, a review found no issues, or all
    /// suggestions have been handled.
    @ViewBuilder private func empty(_ state: ReviewState) -> some View {
        if state.runs.contains(where: { if case .running = $0.state { true } else { false } }) {
            Text("The review continues in the background. Suggestions appear here when it’s done.")
                .foregroundStyle(.supportingText)
                .padding(.horizontal, Layout.cardPadding)
        } else if state.suggestions.isEmpty {
            if model.reviews.isNew(to: model.listing.rows) {
                start
            } else if state.runs.isEmpty {
                ImproveNotice(
                    title: "No suggestions", symbol: ImproveSection.suggestions.symbol,
                    text: Text("The sessions you reviewed don’t need any changes.")
                ) { choose }
            }
        } else {
            ImproveNotice(title: "All suggestions handled", symbol: ImproveSection.suggestions.symbol) {
                Button("Results") { model.show(.results) }.revealedByFocus().accessibilityIdentifier("suggestions:results")
                choose
            }
        }
    }

    /// Explains where suggestions come from on the first visit to this page.
    private var start: some View {
        ImproveNotice(
            title: "No suggestions yet", symbol: ImproveSection.suggestions.symbol,
            text: Text("Select sessions and review them to see suggestions here.")
        ) { choose }
    }

    private var choose: some View {
        Button("Choose sessions") { model.show(.sessions) }.revealedByFocus().accessibilityIdentifier("suggestions:sessions")
    }
}

/// The count in the collapsed sidebar includes all tools and projects. Lists suggestions outside the current scope
/// here. Clicking a row opens them.
private struct PendingElsewhereCard: View {
    let places: [PendingCount]
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let rows = model.reachable(places)
        if !rows.isEmpty {
            Card {
                Text("Pending elsewhere").font(.headline)
            } content: {
                ForEach(rows, id: \.self) { row in
                    Button {
                        model.openSuggestions(of: row.tool, setup: row.setup)
                    } label: {
                        CardRow { label(row) }.contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).clickableRow()
                    .accessibilityIdentifier(identifier(row, in: rows))
                }
            }
            .padding(.top, Layout.sectionSpacing)
        }
    }

    /// Adds the folder ID when the same tool has several rows.
    private func identifier(_ row: PendingCount, in rows: [PendingCount]) -> String {
        let name = "suggestions:elsewhere:\(row.tool)"
        return rows.count { $0.tool == row.tool } > 1 ? "\(name):\(row.setup)" : name
    }

    /// Shows the directory when the tool has several setups. For the current setup, all remaining suggestions belong to
    /// other projects.
    private func label(_ row: PendingCount) -> some View {
        let tool = model.inventory.tools.first { $0.id == row.tool }
        return HStack(spacing: Layout.rowSpacing) {
            ToolBadge(tool: row.tool, size: Layout.sidebarBadgeSize).accessibilityHidden(true)
            Text(verbatim: row.tool.name)
            if model.setup?.setup.id == row.setup {
                Text("Other projects").foregroundStyle(.supportingText)
            } else if let tool, tool.setups.count > 1, let setup = tool.setups.first(where: { $0.id == row.setup }) {
                Text(verbatim: tool.status.location(of: setup)).foregroundStyle(.supportingText)
                    .lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: Layout.rowSpacing)
            Text(row.count, format: .number).monospacedDigit().foregroundStyle(.supportingText)
            ForwardArrow()
        }
    }
}

/// The suggestions listed for a scope. Records the list again when the scope changes or the user returns to this page,
/// even if the order stays the same.
struct ListedSuggestions: Equatable {
    let place: ReviewPlace?
    /// Counts changes of location. No suggestion has been expanded at the new location yet.
    let arrival: Int
    let ids: [String]
}

extension ImproveModel {
    /// Returns `nil` until the state loads so an empty list can't overwrite the saved order.
    func listed(_ items: [Suggestion]) -> ListedSuggestions? {
        reviews.state == nil ? nil : ListedSuggestions(place: listing.source, arrival: arrivals, ids: items.map(\.id))
    }
}

/// The list shared by Suggestions and Results. When the page opens at a specific suggestion, scrolls to it once and
/// leaves the page in place.
struct SuggestionScroll<Header: View, Footer: View>: View {
    let page: ImproveSection
    let width: CGFloat
    let items: [Suggestion]
    @ViewBuilder let header: Header
    @ViewBuilder let footer: Footer
    @Environment(ImproveModel.self) private var model
    @State private var arrival: String?
    /// Only the selected suggestion changes. The page stays the same.
    @State private var stayed = false

    @State private var filled = false
    @State private var squeezed = false
    /// The discussion and card share the active edit. Keying it by suggestion keeps a late save from clearing
    /// an edit on another card.
    @State private var edits: [String: DraftEdit] = [:]

    var body: some View {
        let expanded = items.first { $0.id == model.place.suggestion && $0.status == .open }
        let discussion = expanded.flatMap { $0.id == model.place.look.discussion ? $0 : nil }
        MainAreaView(
            room: width, open: discussion != nil, filled: filled, immediate: false,
            startingWidth: Layout.discussionWidth, squeezed: $squeezed
        ) {
            list.overlay(alignment: .bottom) {
                if discussion == nil { ChangeNotice(changes: model.changes) }
            }
        } detail: { layout in
            if let discussion {
                DiscussionPanel(
                    item: discussion, layout: layout, filled: $filled, squeezed: $squeezed, editing: edits[discussion.id] != nil
                )
                .id(discussion.id)
            }
        }
        .onChange(of: expanded?.id) { previous, _ in
            if let previous { edits[previous] = nil }
        }
        .onChange(of: discussion?.id) { filled = false }
    }

    private var list: some View {
        ScrollViewReader { scroll in
            ImproveScroll {
                header
                ForEach(items, id: \.id) { item in
                    SuggestionCard(item: item, page: page, edit: $edits[item.id])
                        .padding(.bottom, Layout.headerGap)
                        .id(item.id)
                }
                footer
            }
            .onChange(of: model.arrivals, initial: true) { before, now in
                arrival = model.place.suggestion
                stayed = before != now
            }
            .task(id: items.contains { $0.id == arrival } ? arrival : nil) {
                guard let id = arrival, let index = items.firstIndex(where: { $0.id == id }) else { return }
                await Task.yield()
                // The page opens at the top. Skip scrolling to the first item so the header stays visible.
                if !Task.isCancelled, index > 0 || stayed { scroll.scrollTo(id, anchor: .top) }
                arrival = nil
            }
        }
    }
}

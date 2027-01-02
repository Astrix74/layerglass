// Passes search input to the rules for parsing. Searches names immediately and masked file text after a pause in
// typing. Selecting a result navigates to its project, kind, item, or file line.

import SwiftUI

/// The search box floating over the window.
struct SearchPalette: View {
    @Environment(ConfigurationModel.self) private var model
    /// Highlights the entire input area in the system focus color while search has exclusive keyboard focus. Switching
    /// windows hides the highlight.
    @Environment(\.appearsActive) private var appearsActive
    @State private var typed = ""
    @State private var presented = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// The selected result index.
    @State private var at = 0
    @State private var groups: [ResultGroup] = []
    /// Builds one view tree per result set. When content overflows, the scroll container limits its height and follows
    /// keyboard selection.
    @State private var rowsHeight = Layout.searchListHeight
    /// Keeps "No matches" hidden while the file search for the user's input is still running.
    @State private var looking = false
    /// The request that produced the displayed results. They stop accepting clicks once the user changes context.
    @State private var resultRequest: Request?
    /// Increments on opening the overlay or changing search scope so ordinary result updates don't interrupt typing.
    @State private var focusRequest = 0
    /// AppKit text checking options specific to this search.
    @State private var checks = SearchTextChecks()
    /// The search text and scope together identify a query. Changing either cancels the previous task.
    private struct Request: Hashable {
        /// The user's current search text.
        let text: String
        /// The report, selected setup, tool, and language used to generate results.
        let context: SearchContext
        /// Rejects actions from the previous search even when reopening with identical text and scope.
        let session: Int
    }

    /// The search the interface currently requests.
    private var request: Request { Request(text: typed, context: model.searchContext, session: model.searchSession) }

    /// Keeps one query for the current overlay. Dispatches a background name search as the user types to avoid waiting
    /// first for field layout and then for result layout.
    @State private var lookup: Task<Void, Never>?

    /// The input method and keyboard share the native text binding. Only request preparation runs synchronously.
    /// Parsing, ranking, and file reads run in the background.
    private var input: Binding<String> {
        Binding(
            get: { typed },
            set: { text in
                guard model.searching, text != typed else { return }
                typed = text
                restart(Request(text: text, context: model.searchContext, session: model.searchSession))
            })
    }

    /// Cancels the native query before each change and when the overlay closes so late results can't update the page.
    private func restart(_ next: Request) {
        lookup?.cancel()
        lookup = Task.immediate { await search(next) }
    }

    /// Combines search input, results, and the dimmed backdrop. Updates results for the current query and handles
    /// navigation.
    var body: some View {
        ZStack(alignment: .top) {
            // Close search when the user clicks the dimmed area outside the box.
            Color.scrim
                .opacity(presented ? 1 : 0)
                .animation(reduceMotion ? nil : Motion.state, value: presented)
                .onTapGesture { close() }
                .accessibilityHidden(true)
            // Give instructions and results the same opaque background so the underlying content doesn't tint them.
            VStack(spacing: 0) {
                field
                Divider()
                resultsPanel
            }
            // Draw the outline behind the controls so VoiceOver doesn't hit a decorative shape over the field or
            // results.
            .background {
                RoundedRectangle(cornerRadius: Layout.searchCornerRadius)
                    .strokeBorder(Color(nsColor: .keyboardFocusIndicatorColor), lineWidth: Layout.searchFocusWidth)
                    .opacity(appearsActive ? 1 : 0)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.searchCornerRadius))
            .frame(maxWidth: Layout.searchWidth)
            .padding(.horizontal, Layout.pagePadding)
            .padding(.top, Layout.searchTop)
            .padding(.bottom, Layout.pagePadding)
        }
        // Dim the entire window and measure the search box offset from the very top of the window.
        .ignoresSafeArea()
        // While search is open, keep VoiceOver inside the box and out of the dimmed window behind it.
        .accessibilityAddTraits(model.searching ? .isModal : [])
        .accessibilityHidden(true, isEnabled: !model.searching)
        // Reuse the native field in this window but start a fresh query on every open, even when closing and reopening
        // in one transaction.
        .onChange(of: model.searchSession, initial: true) {
            resetSearch()
            presented = model.searching
            let session = model.searchSession
            Task { @MainActor in
                if model.searching, model.searchSession == session { focusRequest += 1 }
            }
        }
        .onChange(of: model.searching) {
            presented = model.searching
            if !model.searching { resetSearch() }
        }
        .onChange(of: model.searching ? model.searchContext : nil) { previous, context in
            guard previous != nil, let context else { return }
            restart(Request(text: typed, context: context, session: model.searchSession))
        }
        .onDisappear { resetSearch() }
    }

    /// Cancels the lookup, clears the query and results, and restores text checking for this search's editor.
    private func resetSearch() {
        lookup?.cancel()
        lookup = nil
        checks.restore()
        typed = ""
        groups = []
        looking = false
        resultRequest = nil
        at = 0
        rowsHeight = Layout.searchListHeight
    }

    /// The top row with a magnifying glass, text field, and Esc hint.
    private var field: some View {
        @Bindable var model = model
        return HStack(spacing: Layout.searchRowPadding) {
            Image(systemName: "magnifyingglass")
                .font(.title2)
                .foregroundStyle(.supportingText)
            SearchField(
                text: input, active: model.searching, session: model.searchSession,
                focusRequest: focusRequest, checks: checks,
                move: move, submit: openSelected, cancel: close
            )
            .frame(maxWidth: .infinity)
            Toggle("All scopes", isOn: $model.searchEverywhere)
                .toggleStyle(.button)
                .keyboardShortcut("a", modifiers: [.command, .shift])
                .accessibilityIdentifier("search:all")
                .onChange(of: model.searchEverywhere) { if model.searching { focusRequest += 1 } }
            Text(verbatim: "Esc")
                .font(.subheadline)
                .foregroundStyle(.supportingText)
        }
        .padding(.horizontal, Layout.searchInset)
        .frame(height: Layout.searchFieldHeight)
    }

    /// The lower panel shows results or recently opened pages, with keyboard instructions at the bottom.
    private var resultsPanel: some View {
        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView {
                    rows.onGeometryChange(for: CGFloat.self) {
                        $0.size.height
                    } action: {
                        rowsHeight = $0
                    }
                }
                .frame(maxHeight: min(rowsHeight, Layout.searchListHeight))
                .onChange(of: at) { proxy.scrollTo(at) }
            }
            HStack(spacing: Layout.cardPadding) {
                Text("↑↓ Choose")
                Text("Enter Open")
                Text("Esc Close")
            }
            .font(.subheadline)
            .foregroundStyle(.supportingText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Layout.searchInset)
            .padding(.vertical, Layout.searchListPadding)
            .fixedSize(horizontal: false, vertical: true)
            .layoutPriority(1)
        }
    }

    /// Result rows and recently viewed pages share spacing and focus order.
    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .padding(.horizontal, Layout.searchListPadding)
            .padding(.top, Layout.searchListTop)
            .padding(.bottom, Layout.searchListPadding)
    }

    /// Shows recently opened pages and a usage hint before typing, then grouped results. Never echoes the query when
    /// nothing matches.
    @ViewBuilder private var content: some View {
        // A snapshot refresh, scope change, or reordering can occur between mouse down and mouse up. Accept actions
        // only for the session and position that produced this row.
        let displayed = model.searching ? request : nil
        if !model.searching {
            EmptyView()
        } else if typed.trim.isEmpty {
            let recent = model.recentPages
            let selection = selectedIndex(in: recent.count)
            if !recent.isEmpty {
                GroupTitle(text: String(localized: "Recently opened"))
            }
            ForEach(Array(recent.enumerated()), id: \.offset) { index, page in
                PaletteRow(selected: index == selection) {
                    PageLine(page: page, selected: index == selection)
                } action: {
                    guard model.searching, displayed == request else { return }
                    let current = model.recentPages
                    guard current.indices.contains(index), current[index] == page else { return }
                    open(page)
                }
                .id(index)
            }
            Tip()
        } else if let resultRequest, !resultRequest.context.hasSameScope(as: model.searchContext) {
            // Remove the old scope's results from both the display and the accessibility tree before `onChange` starts
            // another search.
            EmptyView()
        } else if groups.allSatisfy({ $0.results.isEmpty }), !looking, resultRequest == request {
            // The user may have pasted a secret. Never echo the input in results, accessibility labels, or the message
            // for no matches.
            let context = model.searchContext
            Group {
                if !context.everywhere && context.near == nil { Text("Check incomplete") } else { Text("No matches") }
            }
            .foregroundStyle(.supportingText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Layout.searchRowPadding)
        } else {
            // The selection is fixed for this layout pass. Avoid recounting all groups and allocating a full results
            // array for each row.
            let selection = selectedIndex(in: resultCount)
            ForEach(numberedGroups, id: \.label) { group in
                GroupTitle(text: group.label.title)
                ForEach(group.results.indices, id: \.self) { offset in
                    let index = group.start + offset
                    let result = group.results[offset]
                    PaletteRow(selected: index == selection) {
                        ResultLine(result: result, selected: index == selection)
                    } action: {
                        guard model.searching, displayed == request, resultAt(index) == result else { return }
                        open(result)
                    }
                    .id(index)
                }
            }
        }
    }

    /// Arranges results in one column. Each result has a position across the entire column for Up and Down arrow
    /// navigation.
    private var numberedGroups: [(label: GroupLabel, start: Int, results: [SearchResult])] {
        var next = 0
        return groups.map { group in
            defer { next += group.results.count }
            return (group.label, next, group.results)
        }
    }

    /// Groups are already in final order. Counting reads only each group's result count.
    private var resultCount: Int { groups.reduce(0) { $0 + $1.results.count } }

    /// Keeps the selection within visible results after updates. An empty list uses its index only for layout.
    private func selectedIndex(in count: Int) -> Int { min(at, max(0, count - 1)) }

    /// Arrow key announcements and Return use the same position in the grouped results. Results from earlier searches
    /// reject actions.
    private var selectedResult: SearchResult? {
        resultAt(selectedIndex(in: resultCount))
    }

    /// Checks the current result at the same position for mouse and keyboard actions without copying the whole result
    /// set.
    private func resultAt(_ position: Int) -> SearchResult? {
        guard resultRequest == request else { return nil }
        var index = position
        for group in groups {
            if index < group.results.count { return group.results[index] }
            index -= group.results.count
        }
        return nil
    }

    /// Moves one row up or down and wraps at either end. During composition, such as before choosing a character in
    /// Pinyin, leaves the arrow keys to the input method for candidate selection.
    private func move(by step: Int) {
        let recent = typed.trim.isEmpty ? model.recentPages : nil
        let count = recent?.count ?? (resultRequest == request ? resultCount : 0)
        guard count > 0 else { return }
        at = (selectedIndex(in: count) + step + count) % count
        // Keyboard focus stays in the field, so announce the current row explicitly.
        let name = recent.map { model.title(of: $0[at]) } ?? selectedResult?.title
        if let name { AccessibilityNotification.Announcement(name).post() }
    }

    /// Opens the selected result on Return.
    private func openSelected() {
        guard model.searching else { return }
        if typed.trim.isEmpty {
            let recent = model.recentPages
            if !recent.isEmpty { open(recent[selectedIndex(in: recent.count)]) }
        } else if let selectedResult {
            open(selectedResult)
        }
    }

    /// Stops input and search synchronously before the exit animation so a quickly reopened session can take focus
    /// immediately.
    private func close() {
        checks.finish()
        resetSearch()
        model.searching = false
    }

    /// Navigates to a recently opened page.
    private func open(_ page: Page) {
        close()
        model.visit(page)
    }

    /// Opens a result by navigating to its page and section, opening its item, or opening its file and highlighting the
    /// matching line.
    private func open(_ result: SearchResult) {
        guard resultRequest == request else { return }
        close()
        model.open(result)
    }

    /// Searches for the current input. Shows name matches immediately, searches file text after a short pause, then
    /// ranks the results again. A text change invalidates this search. If only the report changes, reruns the full
    /// search immediately before replacing results and preserves the selection.
    private func search(_ requested: Request) async {
        let text = requested.text
        let rangeChanged = resultRequest.map { !$0.context.hasSameScope(as: requested.context) } ?? false
        // Reuse only delivered results. A canceled request may not even have finished searching names.
        let newQuery = resultRequest?.text != text || rangeChanged
        if rangeChanged {
            groups = []
            resultRequest = nil
        }
        if newQuery { at = 0 }
        guard !text.trim.isEmpty else {
            guard resultRequest != nil || looking else { return }
            groups = []
            looking = false
            resultRequest = nil
            return
        }
        guard let snapshot = model.snapshot else { return }
        looking = true
        let publish: (([ResultGroup]) -> Void)? =
            newQuery
            ? { names in
                guard !Task.isCancelled, model.searching, requested == request else { return }
                groups = names
                resultRequest = requested
            } : nil
        let found = await model.search(text, snapshot: snapshot, context: requested.context, publishNames: publish)
        guard !Task.isCancelled, model.searching, requested == request else { return }
        groups = found
        resultRequest = requested
        looking = false
    }
}

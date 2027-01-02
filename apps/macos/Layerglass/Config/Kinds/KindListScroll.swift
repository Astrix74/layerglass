// Handles scroll requests for kind lists and waits for the width to settle. Each request identifies the page, tool,
// setup and kind. SwiftUI's task(id:) cancels the wait when another request replaces it.

import SwiftUI

/// Identifies the current list. After a page or setup change, a delayed request for the old list can't scroll the new
/// one.
struct KindListContext: Hashable {
    /// The current Overview, tool page or project page.
    let page: Page
    /// The tool shown in this list.
    let tool: ToolId?
    /// The ID of the setup this tool uses.
    let setup: String?
    /// The selected kind or Source files.
    let tab: KindTab
}

/// The page and target row a scroll request waits for. If layout hasn't reached the row yet, waits for the row's
/// preference value.
struct KindListScroll: Hashable {
    /// The list this request belongs to.
    let context: KindListContext
    /// The search target in the current list, or nil for an ordinary kind change.
    let wanted: String?
    /// The ID of the target row already laid out.
    let placed: String?
}

/// Tracks the last change in list width. Only the timestamp changes on each frame. The pending scroll task resumes once
/// the width settles.
@MainActor final class ListResizing {
    /// The last time a width change was measured.
    private var last: ContinuousClock.Instant?

    /// Records when the list measures a new width.
    func note() {
        last = .now
    }

    /// Allows one layout pass, then waits for the width to settle. Throws immediately on cancellation so a page the
    /// user has left doesn't keep the main thread waiting.
    func still() async throws {
        repeat {
            try await Task.sleep(for: Motion.still)
        } while last.map { ContinuousClock.now - $0 < Motion.still } ?? false
        try Task.checkCancellation()
    }
}

/// Shares one native scroll container across the window's main column. Rebuilds content only when the scope or kind
/// changes to avoid adding system observers to the window on every page switch.
struct WorkspaceScroll<Content: View>: View {
    /// Builds content for the current scope. Window layout and scroll positioning don't need to know the specific view
    /// type of each page.
    @ViewBuilder let content: () -> Content
    @Environment(ConfigurationModel.self) private var model: ConfigurationModel?
    /// Jumps directly to the search result row when Reduce Motion is on.
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// Waits for the layout to finish making room for the detail column, then positions the target using the actual row
    /// height.
    @State private var resizing = ListResizing()
    /// Records only transitions to or from the top of the page. Switching pages while already at the top skips another
    /// anchor lookup and layout pass.
    @State private var scrolled = false
    /// The search target row already present in the current layout.
    @State private var placedRow: String?

    /// Returns to the top immediately on ordinary page switches. Refreshing the same scope preserves the scroll
    /// position. Only jumps from search or Sharing wait for layout.
    var body: some View {
        let request = scrollRequest
        ScrollViewReader { scroll in
            ScrollView {
                content()
                    .frame(maxWidth: Layout.pageWidth, alignment: .leading)
                    .frame(maxWidth: .infinity)
                    .padding(Layout.pagePadding)
                    .onGeometryChange(for: CGFloat.self) {
                        $0.size.width
                    } action: { _ in
                        resizing.note()
                    }
                    .id(Anchor.top)
            }
            .toolbarEdge(scrolled: $scrolled)
            // Switch content using the full current scroll area. Navigating through history doesn't require
            // recalculating the widths of the detail and main columns.
            .transaction(value: request?.context) { transaction in
                transaction.animation = nil
                transaction.disablesAnimations = true
            }
            .defaultScrollAnchor(centerLoading(request?.context) ? .center : .top, for: .alignment)
            .onPreferenceChange(RevealedRowPreference.self) { placedRow = $0 }
            .onChange(of: request?.context) {
                if request == nil { placedRow = nil }
                if scrolled, request?.wanted == nil { scroll.scrollTo(Anchor.top, anchor: .top) }
            }
            .task(id: request?.wanted == nil ? nil : request) {
                guard let model, let request, let wanted = request.wanted else { return }
                do { try await resizing.still() } catch { return }
                guard !Task.isCancelled, !model.retired, request == scrollRequest else { return }
                // In a lazy layout, bring the offscreen row into view by ID first. On the next pass, center it using
                // the actual height reported by layout.
                guard request.placed == wanted else {
                    scroll.scrollTo(wanted, anchor: .center)
                    return
                }
                Motion.moving(reduce: reduceMotion) { scroll.scrollTo(wanted, anchor: .center) }
                model.reveal = nil
            }
        }
        .background(Color.page)
    }

    /// Uses a marker separate from item IDs so configuration names can't collide with the scroll target.
    private enum Anchor: Hashable { case top }

    /// Uses the same centered progress ring for all tool kinds while switching directories.
    private func centerLoading(_ context: KindListContext?) -> Bool {
        guard let model, let context, case .tool(let id) = context.page, let tool = model.tool(id) else { return false }
        return model.isLoadingSetup(for: tool)
    }

    /// Excludes the report version from page identity. Until a project is ready, preserves the selected kind without
    /// using data from This Mac to locate the target.
    private var scrollRequest: KindListScroll? {
        guard let model else { return nil }
        let page = model.navigation.current
        let tool = model.currentTool
        let setup = tool.flatMap(model.tool).flatMap(model.shownSetup(of:))
        let kinds = model.visibleKinds
        let tab: KindTab
        if case .project(let id) = page, model.projectData(for: id) == nil {
            tab = model.navigation.location.tab ?? .summary
        } else {
            tab = model.navigation.location.selection(in: kinds)
        }
        let context = KindListContext(page: page, tool: tool, setup: setup?.id, tab: tab)
        let wanted: String? =
            if case .kind(let kind) = tab, let row = model.reveal.map(model.mergedRow(of:)),
                kinds.first(where: { $0.id == kind })?.items.contains(where: { $0.id == row }) == true
            { row } else { nil }
        return KindListScroll(context: context, wanted: wanted, placed: placedRow)
    }
}

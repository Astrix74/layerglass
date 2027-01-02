// The detail column follows ConfigurationModel's navigation history to show items or source files and go back to the
// previous entry. The title scrolls with the text. MainAreaView allocates the width. Esc restores a manually expanded
// column if both columns fit. Otherwise it closes the detail column.

import SwiftUI

/// The detail column.
struct PanelView: View {
    let layout: DetailLayout
    @Environment(ConfigurationModel.self) private var model
    /// Tracks whether the current title has scrolled out of view. The title writes this state and the header displays
    /// it.
    @State private var title = PanelTitleState()

    /// Maps the current navigation entry to an item or file while keeping header actions available.
    var body: some View {
        let selection = PanelIdentity(entry: model.panel.current, again: model.panel.shownAgain)
        // Show the target immediately on click or keyboard activation. Keep the text out of the transition and remove
        // the old unmasked view synchronously.
        VStack(spacing: 0) {
            // The system may still list hidden native buttons. On close, remove the header and shortcuts, leaving only
            // an empty viewport.
            if model.panel.isOpen {
                PanelHeader(filled: layout.filling(Bindable(model).panel.filled))
            }
            // Remove unmasked text, source text, and item content synchronously on identity changes so they stay out of
            // transitions.
            DetailPage(selection: selection)
                .modifier(layout)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color.page)
        .environment(title)
    }
}

/// Items and source text share a native scroll view. When returning to a longer item, waits until asynchronously loaded
/// text is tall enough to restore the vertical position.
private struct DetailPage: View {
    /// The current item and the number of repeat jumps to it. Files and the closed panel have no item.
    let selection: PanelIdentity
    /// The current reading position lives only in this detail navigation history.
    @Environment(ConfigurationModel.self) private var model
    /// Lets SwiftUI restore the position in points so the list can release old content.
    @State private var position = ScrollPosition()
    /// The item that owns the current scroll task. Keeps stale geometry callbacks from writing to the new item's
    /// history.
    @State private var active: PanelIdentity?
    /// Ends restoration only when the system reports reaching the target. Asynchronous loading can change the
    /// scrollable height repeatedly.
    @State private var restore: CGFloat?
    /// Scroll positions align to screen pixels, so a difference of at most one physical pixel counts as reaching the
    /// target.
    @Environment(\.pixelLength) private var pixel

    /// The reading position belongs to the history entry. A page's fade-in mustn't animate scrolling from the top to
    /// that position.
    private func jump(to offset: CGFloat) {
        var transaction = Transaction(animation: nil)
        transaction.disablesAnimations = true
        transaction.scrollContentOffsetAdjustmentBehavior = .disabled
        withTransaction(transaction) { position.scrollTo(y: offset) }
    }

    /// Manual scrolling affects only the open file. Even a new jump within the same file gets a distinct visit ID.
    @State private var scrolled: PanelIdentity?

    /// Keeps the same native viewport and scroll proxy across pages. Rebuilds only the current item or text.
    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                page(proxy)
                    .id(selection)
                    .transition(.identity)
            }
            .scrollPosition($position)
            // Directories and text arrive in batches. If the viewport briefly reaches the bottom, the system normally
            // keeps it there as each batch arrives. Restore the user's last absolute offset so the viewport doesn't
            // follow the last line as content loads.
            // https://developer.apple.com/documentation/swiftui/transaction/scrollcontentoffsetadjustmentbehavior
            .transaction { $0.scrollContentOffsetAdjustmentBehavior = .disabled }
            .onChange(of: selection, initial: true) {
                active = selection
                scrolled = nil
                let offset = selection.item.flatMap { model.panelMemory.offsets[.item($0)] } ?? 0
                restore = offset > 0 ? offset : nil
                // The system clamps a nonzero offset requested in an empty viewport to the top. Repeating that request
                // after layout may not trigger scrolling. Closing leaves the viewport empty, so wait for the next
                // actual item before scrolling to the top.
                if selection.entry != nil, restore == nil { jump(to: 0) }
            }
            .onScrollGeometryChange(for: ScrollGeometry.self) {
                $0
            } action: { _, geometry in
                guard active == selection, let id = selection.item, model.panel.current == .item(id) else { return }
                let bottom = max(0, geometry.contentSize.height + geometry.contentInsets.bottom - geometry.containerSize.height)
                if let restore {
                    guard geometry.containerSize.height > 0, bottom + pixel >= restore else { return }
                    if abs(geometry.contentOffset.y - restore) <= pixel {
                        self.restore = nil
                    } else {
                        jump(to: restore)
                    }
                    return
                }
                // Bounce beyond the content doesn't reflect the reading position. Never save a negative offset or one
                // past the end as the next restoration target.
                model.panelMemory.offsets[.item(id)] = min(bottom, max(0, geometry.contentOffset.y))
            }
            .onScrollPhaseChange { _, phase, context in
                // Stop waiting only when the user actually scrolls. The system's tracking phase can end with a touch
                // that never scrolls.
                guard active == selection, phase == .interacting, model.panel.current == selection.entry else { return }
                if selection.item == nil { scrolled = selection }
                guard restore != nil, let id = selection.item else { return }
                restore = nil
                model.panelMemory.offsets[.item(id)] = context.geometry.contentOffset.y
            }
        }
    }

    /// Reads files by IDs registered in the current snapshot. Line numbers and jumps belong only to this visit.
    @ViewBuilder private func page(_ proxy: ScrollViewProxy) -> some View {
        switch selection.entry {
        case .file(let id, let lines, let revision):
            FileDetailView(
                fileID: id, lines: lines, expectedRevision: revision,
                userScrolled: scrolled == selection, scrollTo: { proxy.scrollTo($0, anchor: .center) })
        case .resource(let member):
            FileDetailView(
                fileID: member.id, lines: nil, expectedRevision: nil, resource: member.source,
                userScrolled: scrolled == selection, scrollTo: { proxy.scrollTo($0, anchor: .center) })
        case .item(let id):
            ItemDetailView(id: id).padding(Layout.panelPadding)
        case nil:
            EmptyView()
        }
    }
}

/// Identifies the detail page by what's on display and how often search has reopened it. When the identity changes,
/// SwiftUI redraws the page, masks revealed secrets, and scrolls the full file back to the requested line.
private struct PanelIdentity: Hashable {
    /// The displayed entry, or `nil` when the column is closed.
    let entry: PanelEntry?
    /// How many times search has reopened this entry (`PanelState.shownAgain`).
    let again: Int

    /// Files and directory resources use their own source readers.
    var item: String? {
        guard case .item(let id) = entry else { return nil }
        return id
    }
}

/// The top row of the detail column.
private struct PanelHeader: View {
    let filled: Binding<Bool>
    @Environment(ConfigurationModel.self) private var model
    /// Whether the current title has scrolled out of view.
    @Environment(PanelTitleState.self) private var title

    /// Shows the title that scrolled out of view and the item's source in the middle, with a documentation button on
    /// the right.
    var body: some View {
        PanelBar(
            back: model.panel.canGoBack ? { model.panel.back() } : nil,
            filled: filled,
            squeezed: Binding(get: { model.panelSqueezed }, set: { model.panelSqueezed = $0 }),
            close: { model.panel.close() }
        ) {
            // Keep the name here once the title scrolls out of view. Truncate long names in the middle so both ends
            // remain visible.
            if let scrolled = title.scrolled {
                Text(verbatim: scrolled.name)
                    .font(scrolled.mono ? .headline.monospaced() : .headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .layoutPriority(1)
                    .transition(.opacity)
                    .accessibilityIdentifier("panel:title")
            }
            if let crumb {
                Text(verbatim: crumb)
                    .font(.callout)
                    .foregroundStyle(.supportingText)
                    .lineLimit(1)
            }
            Spacer()
            if let docs {
                DocsLink(url: docs) {
                    Label("Docs", systemImage: "arrow.up.right.square")
                }
            }
        }
        // Update the title and source together on their shared line so the text doesn't overlap during animation.
        .animation(nil, value: title.scrolled)
    }

    /// Shows "Kind › Source" for items and "File" for files. Shows nothing if the item hasn't loaded yet or is gone.
    private var crumb: String? {
        guard case .item(let id) = model.panel.current else { return String(localized: "File") }
        return model.index.items[id].map {
            "\($0.kindName) › \(SourceGroups.sourceName($0.item, index: model.index))"
        }
    }

    /// The page the documentation button opens. Files have no documentation page.
    private var docs: String? {
        guard case .item(let id) = model.panel.current, let placed = model.index.items[id] else { return nil }
        return placed.docs
    }
}

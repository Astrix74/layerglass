// The session list header shows where sessions are stored. Below it, sessions appear one per row, grouped by date.
import SwiftUI

/// Sessions for the current tool and scope.
struct SessionListPage: View {
    private static let header = "sessions:header"

    @Environment(ImproveModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Scrolls to the top before searching if the filter field has scrolled out of view.
    var body: some View {
        ScrollViewReader { scroll in
            page.onChange(of: model.finding) {
                if model.finding, model.session == nil { scroll.scrollTo(Self.header, anchor: .top) }
            }
        }
    }

    /// Keeps the header visible while the content below changes with the read result.
    private var page: some View {
        let listing = model.listing
        return ImproveScroll {
            SessionListHeader()
                .padding(.bottom, Layout.cardPadding)
                .id(Self.header)
            switch listing.state {
            case .loading:
                ReadingProgress().padding(.top, Layout.pagePadding)
            case .unsupported:
                UnsupportedTool(tool: model.place.tool)
            case .failed(let reason):
                ImproveNotice("Couldn’t read the sessions", symbol: "exclamationmark.triangle", text: Text(verbatim: reason))
            case .ready:
                if model.setup == nil {
                    NoTools()
                } else if listing.rows.isEmpty {
                    ImproveNotice(
                        "No sessions here", symbol: ImproveSection.sessions.symbol,
                        text: Text("Sessions appear here after you use the tool in this scope."))
                } else {
                    if let tool = model.place.tool, model.canReview, model.reviews.isNew(to: listing.rows) {
                        Text("Select sessions and \(tool.name) will look for things you keep repeating, then suggest changes to its rules.")
                            .foregroundStyle(.supportingText)
                            .padding(.horizontal, Layout.cardPadding)
                            .padding(.bottom, Layout.sectionSpacing)
                    }
                    SessionRows(rows: listing.visible)
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if listing.canSelect, !listing.selected.isEmpty {
                SelectedSessions().transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(reduceMotion ? Motion.state : Motion.move, value: listing.selected.isEmpty)
        .background {
            if listing.canSelect, model.canReview, model.place.page == .sessions, model.session == nil {
                SessionKeys { event in
                    let flags = event.modifierFlags.intersection([.shift, .option, .command, .control])
                    // While typing in the filter field, ⌘A selects the text in that field.
                    if flags == .command, event.charactersIgnoringModifiers == "a", !(event.window?.firstResponder is NSText) {
                        return listing.selectVisible()
                    }
                    if flags.isEmpty, event.charactersIgnoringModifiers == "\u{1B}" {
                        return listing.clearSelection()
                    }
                    return false
                }
                ReviewKeys()
            }
        }
    }
}

/// The header shows the title, session storage location, and session count, with the filter field below.
private struct SessionListHeader: View {
    @Environment(ImproveModel.self) private var model
    @FocusState private var filtering: Bool

    /// The search button and ⌘K focus the filter field.
    var body: some View {
        @Bindable var listing = model.listing
        VStack(alignment: .leading, spacing: Layout.cardPadding) {
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                ImproveHeading(page: .sessions) {
                    if model.canReview { AutomaticReview() }
                }
                HStack(spacing: Layout.rowSpacing) {
                    if let (tool, setup) = model.setup { SetupChoice(tool: tool, setup: setup, choose: model.show) }
                    if listing.state == .ready, model.setup != nil {
                        Text("\(listing.rows.count) sessions").accessibilityIdentifier("sessions:count")
                    }
                }
                .font(.callout)
                .foregroundStyle(.supportingText)
            }
            if listing.state == .ready, !listing.rows.isEmpty {
                TextField("Filter by title, project, or branch", text: $listing.filter)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.large)
                    .autocorrectionDisabled()
                    .focused($filtering)
                    .onSubmit { filtering = false }
                    .accessibilityIdentifier("sessions:filter")
                    // The list stays underneath an open session, so search requests go to the session page.
                    .onChange(of: model.finding, initial: true) {
                        if model.session == nil, model.finding, model.takeFind() { Task { filtering = true } }
                    }
                    .onKeyPress(.escape) {
                        guard filtering, !listing.filter.isEmpty else { return .ignored }
                        listing.filter = ""
                        return .handled
                    }
            }
        }
    }
}

/// Shows which setup folder holds the sessions and lets users switch when several setups are available.
private struct SetupChoice: View {
    let tool: Tool
    let setup: Setup
    /// Switches setups by setup ID.
    let choose: (String) -> Void

    /// Truncates long paths in the middle and shows the full path in a tooltip.
    var body: some View {
        let place = Text(verbatim: tool.status.location(of: setup)).truncationMode(.middle)
        Group {
            if tool.setups.count > 1 {
                Menu {
                    SetupChoices(tool: tool, setup: setup, choose: choose)
                } label: {
                    place
                }
                .setupMenu()
                .accessibilityIdentifier("sessions:setup")
            } else {
                place
            }
        }
        .lineLimit(1)
        .help(Text(verbatim: tool.status.location(of: setup)))
    }
}

/// Lists tools whose sessions can be read when the current tool's sessions aren't supported yet.
private struct UnsupportedTool: View {
    let tool: ToolId?

    var body: some View {
        let readable = ToolId.supported.filter { readsSessions(tool: $0) }.map(\.name).formatted(.list(type: .and))
        ImproveNotice(
            "Layerglass can’t read \(tool?.name ?? "") sessions yet", symbol: "bubble.left.and.exclamationmark.bubble.right",
            text: Text("Sessions from \(readable) can be read now."))
    }
}

/// Rows grouped by date.
private struct SessionRows: View {
    let rows: [SessionSummary]
    @Environment(ImproveModel.self) private var model

    /// Gives each group a small heading and a single card. Only the first and last rows have rounded corners. Middle
    /// rows are still created on demand.
    var body: some View {
        if rows.isEmpty {
            ContentUnavailableView.search(text: model.listing.filter).frame(maxWidth: .infinity)
        }
        ForEach(SessionDay.lines(rows)) { line in
            switch line {
            case .day(let title, let sessions, let first):
                DayHeading(title: title, sessions: sessions, selectable: model.canReview)
                    .padding(.top, first ? 0 : Layout.sectionSpacing)
                    .padding(.bottom, Layout.cardTitleGap)
            case .session(let row, let first, let last):
                SessionRow(row: row, showsFolder: model.place.project == nil, selectable: model.canReview) { model.open(row.id) }
                    .cardSlice(first: first, last: last)
            }
        }
    }
}

/// The date and group checkbox. The checkbox shows a dash when only some sessions are selected.
private struct DayHeading: View {
    let title: String
    let sessions: [String]
    let selectable: Bool
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let heading = Text(verbatim: title).font(.headline)
        if selectable {
            Toggle(sources: sessions.map(model.listing.selection), isOn: \.self) {
                heading.padding(.leading, Layout.rowSpacing)
            }
            .toggleStyle(.checkbox).controlSize(.large)
            .padding(.leading, SessionRow.checkInset)
            .accessibilityIdentifier("sessions:day:\(title)")
        } else {
            heading.padding(.horizontal, Layout.cardPadding).accessibilityAddTraits(.isHeader)
        }
    }
}

/// A session in the list.
struct SessionRow: View {
    /// The inset from the card's left edge to the checkbox's left edge. The checkbox beside the date aligns with it.
    static let checkInset = Layout.cardPadding

    let row: SessionSummary
    /// Shows the folder where the session ran when viewing the whole Mac.
    var showsFolder = false
    var selectable = false
    let open: () -> Void
    @Environment(ImproveModel.self) private var model

    /// Uses adjacent native controls for selection and opening. Aligns the checkbox with the title's first line.
    var body: some View {
        let title = row.name
        let time = row.lastActive.map { SessionDay.time(Date(milliseconds: $0)) }
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            if selectable {
                Toggle(isOn: model.listing.selection(row.id)) { Text(verbatim: [title, time].compactMap(\.self).joined(separator: ", ")) }
                    .toggleStyle(.checkbox)
                    .labelsHidden()
                    .controlSize(.large)
                    .frame(minWidth: Layout.toolbarControlHeight, minHeight: Layout.toolbarControlHeight)
                    .contentShape(Rectangle())
                    .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + Layout.badgeBaseline }
                    .padding(.leading, Layout.rowSpacing)
                    .accessibilityIdentifier("session-check:\(row.title)")
            }
            Button(action: open) {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                        Text(verbatim: title).font(.headline).lineLimit(2)
                            .fixedSize(horizontal: false, vertical: true)
                            .help(Text(verbatim: title))
                        Spacer(minLength: Layout.rowSpacing)
                        if let count = model.reviews.sessionCounts[row.id] {
                            Text("\(count) suggestions").font(.callout.weight(.medium)).foregroundStyle(Color.accentText)
                                .fixedSize().contentTransition(.numericText())
                        } else if model.reviews.hasReviewed(row) {
                            Text("Reviewed").font(.callout).foregroundStyle(.supportingText).fixedSize()
                        }
                        if let time {
                            Text(verbatim: time).frame(minWidth: Layout.sessionTimeWidth, alignment: .trailing)
                                .font(.callout.monospacedDigit()).foregroundStyle(.supportingText).fixedSize()
                        }
                    }
                    // Preserve both ends of long paths and branch names. In narrow windows, move run details to a
                    // separate line.
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: Layout.headerGap) {
                            origin
                            if !row.facts.isEmpty { Text(verbatim: row.facts) }
                        }
                        VStack(alignment: .leading, spacing: Layout.titleGap) {
                            origin
                            if !row.facts.isEmpty { Text(verbatim: row.facts).lineLimit(2) }
                        }
                    }
                    .font(.callout).foregroundStyle(.supportingText)
                }
                .padding(.leading, selectable ? Layout.tightSpacing : Layout.cardPadding)
                .padding(.trailing, Layout.cardPadding)
                .padding(.vertical, Layout.cardRowPadding)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("session:\(row.title)")
        }
        .clickableRow(selected: selectable && model.listing.selected.contains(row.id))
    }

    /// Gives the project and branch separate icons to help users distinguish sessions with identical names.
    private var origin: some View {
        HStack(spacing: Layout.headerGap) {
            if showsFolder, !row.folder.isEmpty {
                Label(row.folder, systemImage: "folder")
                    .fontWeight(.medium).foregroundStyle(.primary)
                    .help(Text(verbatim: row.folder))
            }
            if let branch = row.branch, !branch.isEmpty {
                Label(branch, systemImage: "arrow.triangle.branch").help(Text(verbatim: branch))
            }
        }
        .labelStyle(.titleAndIcon)
        .lineLimit(1).truncationMode(.middle)
    }
}

private extension Layout {
    /// Reserves a common right edge for times in the same group.
    static let sessionTimeWidth: CGFloat = 44
}

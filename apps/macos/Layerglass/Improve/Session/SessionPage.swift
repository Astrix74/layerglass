// The session page shows the record beside details of the current step. Both quotes and file changes lead back to the
// same timeline.
import SwiftUI

/// The four views of a session.
struct SessionPage: View {
    private static let header = "session:header"

    @Bindable var session: OpenedSession
    let width: CGFloat
    @State private var position = ScrollPosition()
    @State private var readingOffset: CGFloat = 0
    @Environment(ImproveModel.self) private var model

    var body: some View {
        MainAreaView(
            room: width, open: session.panel != nil, filled: session.filled, immediate: false, squeezed: $session.squeezed
        ) {
            ScrollViewReader { scroll in
                ImproveScroll {
                    SessionHeader(session: session).padding(.bottom, Layout.cardPadding).id(Self.header)
                    switch session.state {
                    case .failed(let problem):
                        ImproveNotice("Couldn’t read this session", symbol: "exclamationmark.triangle", text: Text(verbatim: problem))
                    case .ready(let detail):
                        switch session.section {
                        case .timeline: SessionTimeline(session: session)
                        case .files: ChangedFiles(session: session, files: detail.files)
                        case .rules: LoadedRules(session: session, rules: detail.rules)
                        case .info: SessionInformation(detail: detail)
                        }
                    case .reading:
                        ReadingProgress().padding(.top, Layout.pagePadding)
                    }
                }
                .scrollPosition($position)
                .onScrollGeometryChange(for: CGFloat.self) { geometry in
                    let bottom = geometry.contentSize.height + geometry.contentInsets.bottom - geometry.containerSize.height
                    return max(0, min(geometry.contentOffset.y, bottom))
                } action: { _, offset in
                    if session.detail != nil { readingOffset = offset }
                }
                // Errors and spinners reset the viewport to the top. Restore the previous position once the new
                // timeline is ready, giving explicit jumps priority.
                .onChange(of: session.detail != nil) { _, ready in
                    if ready, session.target == nil, readingOffset > 0 { position.scrollTo(y: readingOffset) }
                }
                .pageArrival(when: session.section)
                .task(id: destination) {
                    guard let destination else { return }
                    await Task.yield()
                    guard !Task.isCancelled, session.target == destination else { return }
                    scroll.scrollTo(destination, anchor: .center)
                    session.reached(destination)
                }
                // Scroll back to the top first if the search field is out of view.
                .onChange(of: model.finding) { if model.finding { scroll.scrollTo(Self.header, anchor: .top) } }
                .background {
                    if model.canReview, session.detail != nil { ReviewKeys(session: session.id) }
                    if case .step(let number) = session.panel, session.rows.contains(where: { $0.id == .step(number) }) {
                        SessionKeys(opened: number) { event in
                            // Leave arrow keys to the sidebar, tabs, or input field when they have focus.
                            guard !(event.window?.firstResponder is NSText), !(event.window?.firstResponder is NSControl),
                                event.modifierFlags.intersection([.shift, .option, .command, .control]).isEmpty
                            else { return false }
                            switch event.specialKey {
                            case .upArrow: session.moveStep(by: -1)
                            case .downArrow: session.moveStep(by: 1)
                            default: return false
                            }
                            return true
                        }
                    }
                }
            }
        } detail: { layout in
            SessionPanel(session: session, layout: layout)
        }
    }

    /// Waits for the target group to load before scrolling when a session first opens.
    private var destination: TimelineRow.ID? {
        guard let target = session.target, session.section == .timeline, session.rows.contains(where: { $0.id == target }) else {
            return nil
        }
        return target
    }
}

/// A link back to the list, the title, time, and tool information, followed by related suggestions and controls for
/// switching views.
private struct SessionHeader: View {
    @Bindable var session: OpenedSession
    @Environment(ImproveModel.self) private var model
    @FocusState private var searching: Bool

    var body: some View {
        let summary = session.summary
        VStack(alignment: .leading, spacing: Layout.cardPadding) {
            HStack(alignment: .top, spacing: Layout.headerGap) {
                VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                    Button {
                        model.show(.sessions)
                    } label: {
                        Label("Sessions", systemImage: "chevron.left").labelStyle(.titleAndIcon)
                    }
                    .textAction().font(.callout).accessibilityIdentifier("session:back")
                    Text(verbatim: summary.name)
                        .font(.title2.weight(.semibold))
                        .lineLimit(2)
                        .help(Text(verbatim: summary.name))
                        .accessibilityIdentifier("session:title")
                    // Truncate when space is tight. "Session info" shows the full text. Wrapping to two lines would
                    // push the entire page down when details open.
                    Text(verbatim: facts(summary).joined(separator: " · ")).textSelection(.enabled)
                        .lineLimit(1)
                        .help(Text(verbatim: facts(summary).joined(separator: " · ")))
                        .font(.callout).foregroundStyle(.supportingText)
                    if model.place.project == nil, !summary.folder.isEmpty {
                        Label(summary.folder, systemImage: "folder")
                            .labelStyle(.titleAndIcon).lineLimit(1).truncationMode(.middle)
                            .help(summary.folder)
                            .font(.callout).foregroundStyle(.supportingText)
                            .accessibilityIdentifier("session:folder")
                    }
                }
                Spacer(minLength: 0)
                if model.canReview, session.detail != nil { ReviewButton(session: session.id) }
            }
            RelatedSuggestions(session: session.id)
            if let detail = session.detail {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Layout.headerGap) {
                        sections(detail).fixedSize()
                        Spacer(minLength: 0)
                        search
                    }
                    VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                        sections(detail)
                        search
                    }
                }
                .onChange(of: session.section) { session.panel = nil }
                .onChange(of: session.panel) { if session.panel != nil { searching = false } }
            }
        }
    }

    /// Uses only the start and end times, tool version, and model present in the record.
    private func facts(_ summary: SessionSummary) -> [String] {
        var facts: [String] = []
        if let time = summary.timeRange { facts.append(time) }
        if let tool = model.place.tool { facts.append(summary.toolVersion(tool)) }
        if let model = summary.model { facts.append(model) }
        return facts
    }

    /// Keeps the tabs visible and shows timeline filters only on the timeline.
    private func sections(_ detail: SessionDetail) -> some View {
        Picker("View", selection: $session.section) {
            Text("Timeline").tag(OpenedSession.Section.timeline)
            Text("Files \(detail.files.count)").tag(OpenedSession.Section.files)
            Text("Rules \(detail.rules.count)").tag(OpenedSession.Section.rules)
            Text("Session info").tag(OpenedSession.Section.info)
        }
        .segmentedTabs()
        .accessibilityIdentifier("session:view")
    }

    /// Waits until the next update to focus the input field because it's still unavailable immediately after the detail
    /// overlay closes.
    private func focusWhenAsked() {
        guard model.finding, model.takeFind() else { return }
        Task { searching = true }
    }

    @ViewBuilder private var search: some View {
        if session.section == .timeline {
            HStack(spacing: Layout.rowSpacing) {
                TextField("Search session", text: $session.query)
                    .textFieldStyle(.roundedBorder).autocorrectionDisabled().controlSize(.large)
                    .frame(minWidth: Layout.valueMinWidth)
                    .focused($searching)
                    .onChange(of: model.finding, initial: true) { focusWhenAsked() }
                    .accessibilityIdentifier("session:search")
                Picker("Show", selection: $session.filter) {
                    ForEach(TimelineFilter.allCases, id: \.self) { Text(verbatim: $0.label).tag($0) }
                }
                .labelsHidden().fixedSize()
                .accessibilityIdentifier("session:filter")
            }
        }
    }
}

extension SessionSummary {
    /// Avoids repeating the time when the start and end match or only one was recorded.
    var timeRange: String? {
        if let started, let lastActive, lastActive > started {
            return (Date(milliseconds: started)..<Date(milliseconds: lastActive)).formatted(date: .abbreviated, time: .shortened)
        }
        return (started ?? lastActive).map { Date(milliseconds: $0).formatted(.sessionTime) }
    }

    /// Places the version immediately after the tool name.
    func toolVersion(_ tool: ToolId) -> String {
        [tool.name, version].compactMap(\.self).joined(separator: " ")
    }
}

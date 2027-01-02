// A discussion with the tool about a suggestion. User messages align right, the tool's replies align left, and new
// drafts follow the replies.
import SwiftUI

/// The discussion stays with the expanded card. The heading and composer remain visible while messages scroll.
struct DiscussionPanel: View {
    let item: Suggestion
    let layout: DetailLayout
    @Binding var filled: Bool
    @Binding var squeezed: Bool
    let editing: Bool
    @Environment(ImproveModel.self) private var model
    @State private var position = ScrollPosition()

    /// Distinguishes a change in the space occupied by messages from scrolling through them.
    private struct Viewport: Equatable {
        let bottom: CGFloat
        let readingLatest: Bool

        init(_ geometry: ScrollGeometry) {
            bottom = geometry.contentSize.height + geometry.contentInsets.bottom - geometry.containerSize.height
            readingLatest = geometry.contentOffset.y >= bottom - 1
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            PanelBar(
                back: nil, filled: layout.filling($filled), squeezed: $squeezed, restoreOnClose: false,
                close: { model.look { $0.discussion = nil } }
            ) { Spacer() }
            VStack(alignment: .leading, spacing: Layout.headerGap) {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    Text("Discuss with \(item.tool.name)").font(.title2.weight(.semibold))
                    Text(verbatim: item.title).font(.callout).foregroundStyle(.supportingText)
                        .lineLimit(2).help(Text(verbatim: item.title))
                }
                .padding(.horizontal, Layout.panelPadding)
                messages.overlay(alignment: .bottom) { ChangeNotice(changes: model.changes) }
                if !editing, let problem = model.reviews.errors[.dialogue(item.id)] {
                    Text(verbatim: problem).padding(.horizontal, Layout.panelPadding).accessibilityIdentifier("suggestion:error")
                }
                if model.canReview {
                    DialogueComposer(item: item, reach: model.reach(of: item), editing: editing)
                        .padding(.horizontal, Layout.panelPadding)
                        .padding(.bottom, Layout.panelPadding)
                }
            }
            .modifier(layout)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color.page)
    }

    /// Follows new replies and changes in composer height unless the user is reading older messages.
    private var messages: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                ForEach(item.conversation, id: \.number) { turn in
                    DialogueTurnRow(turn: turn, item: item, editing: editing, covering: filled || squeezed)
                }
            }
            .lineSpacing(Layout.proseLineSpacing)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Layout.panelPadding)
            .padding(.vertical, Layout.rowSpacing)
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .scrollPosition($position)
        .onScrollGeometryChange(for: Viewport.self) {
            Viewport($0)
        } action: { before, now in
            if before.readingLatest, before.bottom != now.bottom, !now.readingLatest {
                position.scrollTo(edge: .bottom)
            }
        }
    }
}

/// One user message and the tool's reply.
private struct DialogueTurnRow: View {
    let turn: DialogueTurn
    let item: Suggestion
    let editing: Bool
    /// Whether the discussion covers the card, which otherwise shows the current draft beside it.
    let covering: Bool
    @Environment(ImproveModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.headerGap) {
            Text(verbatim: words)
                .textSelection(.enabled)
                .padding(.horizontal, Layout.headerGap)
                .padding(.vertical, Layout.rowSpacing)
                .background(Color.accentText.opacity(Layout.selectedTint), in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
                // Have VoiceOver announce the speaker first. Don't override the spoken content of selectable text
                // itself. The system would keep requesting values from both until it crashes.
                .accessibilityElement(children: .contain)
                .accessibilityLabel("You")
                .padding(.leading, Layout.bubbleMargin)
                .frame(maxWidth: .infinity, alignment: .trailing)
            HStack(alignment: .top, spacing: Layout.rowSpacing) {
                ToolBadge(tool: item.tool, size: Layout.sidebarBadgeSize, label: item.tool.name)
                VStack(alignment: .leading, spacing: Layout.rowSpacing) { answer }
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    /// Describes the new scope when the user switches it from the menu without writing a message.
    private var words: String {
        guard turn.message.isEmpty else { return turn.message }
        guard case .project(let id) = turn.scope else { return String(localized: "Make this apply to all projects") }
        let project = item.quotes.lazy.compactMap(\.session.project).first { $0.id == id }
        return String(localized: "Make this apply only to \(project?.title(in: model.inventory.projects) ?? String(localized: "Project"))")
    }

    @ViewBuilder private var answer: some View {
        switch turn.status {
        case .queued: progress(waiting ? String(localized: "Waiting for other tasks to finish…") : String(localized: "Preparing…"))
        case .running(let step): progress(step?.text ?? String(localized: "Preparing…"))
        case .answered(let reply, let draft):
            VStack(alignment: .leading, spacing: 0) { ReplyText(blocks: ReplyBlock.parse(reply)) }
            if let draft {
                SessionTag(text: String(localized: "Draft \(draft)"))
                if covering, let current = item.drafts.last, current.number == draft {
                    FileProposals(files: current.files)
                }
            }
        case .failed(.cancelled, _):
            Text("You stopped this. The suggestion didn’t change.").foregroundStyle(.supportingText)
            again
        case .failed(let reason, let detail):
            FailureText(failure: ReviewFailure(reason: reason, detail: detail, tool: item.tool, changing: false))
            again
        }
    }

    /// Shows current activity and truncates the middle if it won't fit on one line.
    private func progress(_ text: String) -> some View {
        HStack(spacing: Layout.rowSpacing) {
            ProgressView().controlSize(.small)
            Text(verbatim: text).foregroundStyle(.supportingText).lineLimit(1).truncationMode(.middle)
        }
        .frame(minHeight: Layout.sidebarBadgeSize)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("suggestion:progress")
    }

    /// Whether this message must wait in the queue because a review or edit is using the tool.
    private var waiting: Bool {
        guard let state = model.reviews.state else { return false }
        return state.runs.contains { if case .running = $0.state { true } else { false } }
            || state.suggestions.contains { if case .changing = $0.status { true } else { false } }
    }

    /// Allows only the last message to be resent unchanged.
    @ViewBuilder private var again: some View {
        if turn.number == item.turns.last?.number, item.status == .open, model.canReview {
            Button("Try again") {
                model.send(turn.message, about: item, from: model.reach(of: item), scope: turn.scope)
            }
            .textAction().font(.callout)
            .disabled(editing || model.reviews.isWorking(.dialogue(item.id)))
            .accessibilityIdentifier("suggestion:again")
        }
    }
}

/// An always-visible input field. Users can write their next message while the tool is answering and send it once the
/// reply is complete.
private struct DialogueComposer: View {
    /// The maximum number of characters the backend accepts at once.
    private static let limit = 4000

    let item: Suggestion
    let reach: Reach
    /// Whether an inline edit is in progress. Sending requires saving or canceling the edit first.
    let editing: Bool
    @FocusState private var focused: Bool
    @State private var clicks = SuggestionClickGuard()
    @Environment(ImproveModel.self) private var model

    private var action: ReviewAction { .dialogue(item.id) }
    private var text: String {
        get { model.visits.unsent[item.id] ?? "" }
        nonmutating set { model.visits.unsent[item.id] = newValue.isEmpty ? nil : newValue }
    }
    private var message: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var tooLong: Bool { message.unicodeScalars.count > Self.limit }
    private var canSend: Bool {
        !message.isEmpty && !tooLong && !editing && item.openTurn == nil && !clicks.settling && !model.reviews.isWorking(action)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            HStack(alignment: .bottom, spacing: Layout.rowSpacing) {
                TextField("Ask a question or request a change", text: Binding(get: { text }, set: { text = $0 }), axis: .vertical)
                    .focused($focused)
                    .textFieldStyle(.roundedBorder).lineLimit(1...6)
                    .onSubmit(send)
                    .accessibilityIdentifier("suggestion:message")
                Button(item.openTurn == nil ? String(localized: "Send") : String(localized: "Stop")) {
                    if let turn = item.openTurn {
                        // Even if cancellation finishes quickly, the second click still means "Stop" and mustn't send
                        // the next message.
                        clicks.settle()
                        model.stop(turn, of: item)
                    } else {
                        send()
                    }
                }
                .disabled(item.openTurn == nil && !canSend)
                .accessibilityIdentifier(item.openTurn == nil ? "suggestion:send" : "suggestion:stop")
            }
            .geometryGroup()
            if tooLong { Text("Use up to 4,000 characters.").font(.callout).foregroundStyle(.supportingText) }
        }
        .task {
            // The panel's buttons enter the key view loop before the field. Let the window finish installing them.
            await Task.yield()
            if !Task.isCancelled { focused = true }
        }
    }

    /// Clears the field only after successful registration so unsent text stays in place.
    private func send() {
        guard canSend else { return }
        let submitted = text
        focused = true
        model.send(message, about: item, from: reach) {
            if text == submitted { text = "" }
        }
    }
}

private extension Layout {
    /// The margin reserved on the left even for long user messages, making the speaker clear.
    static let bubbleMargin: CGFloat = 72
}

// MARK: - Actions

extension ImproveModel {
    /// The proposal currently shown on the card.
    func reach(of item: Suggestion) -> Reach { item.availableReach(place.look.reach(for: item)) }

    /// Selects a scope. Switches to an existing proposal directly or asks the tool to draft one if needed.
    func choose(_ choice: ScopeChoice, for item: Suggestion, from reach: Reach) {
        switch choice.source {
        case .shown: look { $0.choose(choice.scope.reach, for: item) }
        case .earlier:
            update(item) { [id = item.id, revision = item.revision] improve, snapshot in
                try improve.switchScope(snapshot: snapshot, suggestion: id, revision: revision, scope: choice.scope)
            }
        case .tool:
            look { $0.discussion = item.id }
            send("", about: item, from: reach, scope: choice.scope)
        }
    }

    /// Restores an earlier draft. The backend saves it as a new draft.
    func restore(_ draft: UInt32, of item: Suggestion) {
        guard draft != item.drafts.last?.number else { return }
        update(item) { [id = item.id, revision = item.revision] improve, snapshot in
            try improve.restoreDraft(snapshot: snapshot, suggestion: id, revision: revision, draft: draft)
        }
    }

    /// Saves the user's edits and leaves the text in place if the save fails.
    func save(_ edit: DraftEdit, of item: Suggestion, done: @escaping () -> Void) {
        update(item, done: done) { [id = item.id] improve, snapshot in
            try improve.editDraft(
                snapshot: snapshot, suggestion: id, revision: edit.revision, source: edit.reach, changes: edit.texts)
        }
    }

    /// Sends a message using the scope on the card when `scope` is `nil`. The tool runs in the background. Calls `sent`
    /// after registration.
    func send(
        _ message: String, about item: Suggestion, from reach: Reach, scope: DraftScope? = nil, sent: @escaping () -> Void = {}
    ) {
        guard let snapshot else { return }
        reviews.perform(.dialogue(item.id)) { [id = item.id, revision = item.revision] improve, _ in
            try improve.sendMessage(
                snapshot: snapshot, suggestion: id, revision: revision, source: reach, scope: scope, message: message)
        } success: { _ in
            sent()
        }
    }

    /// Stops the pending reply without changing the draft.
    func stop(_ turn: DialogueTurn, of item: Suggestion) {
        reviews.perform(.dialogue(item.id)) { [id = item.id, number = turn.number] improve, _ in
            improve.cancelMessage(suggestion: id, turn: number)
        }
    }

    /// Edits the draft locally without starting the tool. Uses the new draft returned by the backend immediately,
    /// without waiting for the next read.
    private func update(
        _ item: Suggestion, done: @escaping () -> Void = {}, work: @escaping @Sendable (Improve, Snapshot) throws -> Suggestion
    ) {
        guard let snapshot else { return }
        reviews.perform(.dialogue(item.id)) { improve, _ in
            try work(improve, snapshot)
        } success: { [weak self] updated in
            guard let self else { return }
            reviews.replace(updated)
            look { $0.choose(updated.reach, for: updated) }
            done()
        }
    }
}

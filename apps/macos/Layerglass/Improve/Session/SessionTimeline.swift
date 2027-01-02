// Each user message has a timeline card. The collapsed card shows the agent's final reply. Expanding it lists every
// step in chronological order.
import SwiftUI

/// Arranges groups and steps in a single column. The enclosing lazy stack builds row views on demand. Rows from the
/// same group form one card.
struct SessionTimeline: View {
    let session: OpenedSession

    /// Filtering may leave no rows.
    var body: some View {
        if session.rows.isEmpty {
            ImproveNotice("Nothing matches this filter", symbol: "line.3.horizontal.decrease.circle")
        }
        ForEach(session.rows) { row in
            let last = session.ends.contains(row.id)
            switch row {
            case .day(let day, _):
                Text(day, format: .dateTime.month().day().weekday())
                    .font(.headline)
                    .padding(.horizontal, Layout.cardPadding)
                    .padding(.top, row == session.rows.first ? 0 : Layout.sectionSpacing)
                    .accessibilityAddTraits(.isHeader)
                    .id(row.id)
            case .turn(let turn, let open):
                TurnRow(turn: turn, open: open, session: session)
                    .flashing(session.flashed == row.id)
                    .cardSlice(first: true, last: last)
                    .padding(.top, row == session.rows.first ? 0 : Layout.headerGap)
                    .id(row.id)
            case .step(let step):
                StepRow(step: step, outcome: session.outcomes.row(step.number), selected: session.panel == .step(step.number)) {
                    session.panel = .step(step.number)
                }
                .onAppear { session.want(step) }
                .onDisappear { session.outcomes.leave(step.number) }
                .onChange(of: step) { session.want(step) }
                .cardSlice(first: false, last: last)
                .id(row.id)
            case .more(let turn, _, _):
                // Fetch the next page when this scrolls into view.
                ProgressView().controlSize(.small)
                    .frame(maxWidth: .infinity)
                    .padding(Layout.cardRowPadding)
                    .cardSlice(first: false, last: last)
                    .onAppear { session.fetch(turn) }
            case .rest(let turn, let count):
                Button {
                    session.showWhole(turn)
                } label: {
                    Text(session.filter == .all ? "Show all \(count) steps" : "Show all \(count) steps of this type")
                        .font(.callout)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.leading, StepRow.indent)
                        .padding(.vertical, Layout.rowSpacing)
                        .contentShape(Rectangle())
                }
                .textAction().clickableRow()
                .cardSlice(first: false, last: last)
                .accessibilityIdentifier("turn:\(turn):all")
                .id(row.id)
            }
        }
    }
}

/// A message, the agent's final reply, and a one-line summary. Clicking anywhere expands the card to show more of the
/// message and the steps below it.
private struct TurnRow: View {
    /// The maximum number of lines to show for a user message when collapsed.
    private static let lines = 8
    /// The character limit for showing automatically generated content on one line without expansion.
    private static let oneLine = 60

    let turn: SessionTurn
    let open: Bool
    let session: OpenedSession
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if canOpen {
                Button {
                    session.toggle(turn.number) { change in Motion.moving(reduce: reduceMotion, change) }
                } label: {
                    content.contentShape(Rectangle())
                }
                .buttonStyle(.plain).clickableRow()
                .accessibilityElement(children: .combine)
                .accessibilityValue(open ? Text("Expanded") : Text("Collapsed"))
                .accessibilityIdentifier("turn:\(turn.number)")
            } else {
                content
            }
            if turn.shortened, open || !canOpen {
                Button("Show full message") { session.panel = .words(turn.number) }
                    .textAction().font(.callout)
                    .padding(.leading, StepRow.indent)
                    .padding(.bottom, Layout.rowSpacing)
                    .accessibilityIdentifier("turn:\(turn.number):words")
                if open {
                    facts.padding(.leading, StepRow.indent).padding(.bottom, Layout.rowSpacing)
                }
            }
        }
        .contextMenu {
            Button("Copy message") { session.copy(turn) }.accessibilityIdentifier("turn:\(turn.number):copy")
        }
    }

    /// Allows expansion when the message itself contains a preview in sections, even before the tool replies.
    private var canOpen: Bool {
        if turn.steps > 0 || !turn.fragments.isEmpty { return true }
        return turn.speaker.isUser ? false : turn.text.contains(where: \.isNewline) || turn.text.count > Self.oneLine
    }

    /// Shows the question and answer when collapsed. When expanded, the reply appears in the steps below, so it isn't
    /// repeated.
    private var content: some View {
        let heading = MessageHeading(speaker: turn.speaker, text: turn.text)
        return HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            DisclosureArrow(open: open).opacity(canOpen ? 1 : 0)
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                if turn.speaker != .user { speaker(heading.label) }
                if !turn.fragments.isEmpty {
                    MessageFragments(fragments: turn.fragments, open: open)
                } else if !heading.content.isEmpty {
                    Text(verbatim: heading.content)
                        .fontWeight(turn.speaker.isUser ? .medium : .regular)
                        .foregroundStyle(turn.speaker.isUser ? AnyShapeStyle(.primary) : AnyShapeStyle(.supportingText))
                        .lineLimit(open || !canOpen ? nil : turn.speaker.isUser ? Self.lines : 1)
                }
                if !open, !turn.reply.isEmpty {
                    Text(ReplyBlock.references(TextPieces.prose(turn.reply))).lineLimit(2).foregroundStyle(.supportingText)
                }
                // Keep "Show full message" immediately after the message and put the summary below it.
                if !(open && turn.shortened) { facts }
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: Layout.readableWidth, alignment: .leading)
            Spacer(minLength: Layout.rowSpacing)
            if let time = turn.time {
                Text(Date(milliseconds: time), format: .dateTime.hour().minute())
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.supportingText)
                    .fixedSize()
            }
        }
        .padding(.horizontal, Layout.cardPadding)
        .padding(.vertical, Layout.cardRowPadding)
    }

    /// Shows the step count and duration for this turn and adds the token count when expanded.
    private var facts: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            if !turn.summary.isEmpty { Text(verbatim: turn.summary) }
            if open, let tokens = turn.tokens { Text("Tokens: \(tokens.parts.joined(separator: " · "))") }
        }
        .font(.callout).foregroundStyle(.supportingText)
    }

    /// Identifies the source of messages the user didn't send directly.
    private func speaker(_ label: String) -> some View {
        HStack(spacing: Layout.rowSpacing) {
            Image(systemName: turn.speaker.symbol)
                .foregroundStyle(turn.speaker.isUser ? Color.accentText : .secondary)
                .accessibilityHidden(true)
            Text(verbatim: label).font(.callout.weight(.medium))
        }
    }
}

/// Shows each step on two lines. The first describes what happened and when. The second shows the outcome and duration.
struct StepRow: View {
    /// Aligns the icon with the text of the message above.
    static let indent = Layout.cardPadding + Layout.disclosureWidth + Layout.rowSpacing

    let step: SessionStep
    /// The outcome read from the record. Reserves space until it loads.
    let outcome: StepOutcome
    /// Whether the detail column currently shows this step.
    var selected = false
    /// Opens this step in the detail column.
    let open: () -> Void

    /// Whether the text comes from the agent and uses inline Markdown styling.
    private var isProse: Bool { step.kind == .reply || step.kind == .thinking }

    /// A step can't open if it has neither content nor a subagent session.
    var body: some View {
        Button(action: open) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                Image(systemName: step.kind.symbol)
                    .foregroundStyle(.secondary)
                    .frame(width: Layout.sidebarBadgeSize)
                    .accessibilityLabel(Text(verbatim: step.kind.label))
                    .help(Text(verbatim: step.kind.label))
                VStack(alignment: .leading, spacing: Layout.titleGap) {
                    Text(isProse ? ReplyBlock.references(TextPieces.prose(step.heading)) : AttributedString(step.heading))
                        .font(step.kind == .command ? .callout.monospaced() : .callout)
                        .lineLimit(isProse ? 3 : 1)
                        .truncationMode(step.kind == .command ? .tail : .middle)
                        .multilineTextAlignment(.leading)
                    result
                }
                Spacer(minLength: Layout.rowSpacing)
                if let label = step.outcomeLabel { SessionTag(text: label, tint: step.status.tint) }
                timing
            }
            .padding(.leading, Self.indent)
            .padding(.trailing, Layout.cardPadding)
            .padding(.vertical, Layout.rowSpacing)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .clickableRow(selected: selected)
        .disabled(!step.hasContent && step.subagent == nil)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("step:\(step.number)")
    }

    /// Shows counts of lines added and removed for edits. Other actions show a line from the output that describes the
    /// result.
    @ViewBuilder private var result: some View {
        let text = outcome.preview.map(step.result) ?? (step.expectsResult ? " " : "")
        let changed = max(step.added ?? 0, step.removed ?? 0) > 0
        if changed || !text.isEmpty {
            HStack(spacing: Layout.rowSpacing) {
                LineChange(added: step.added ?? 0, removed: step.removed ?? 0)
                if !text.isEmpty { Text(verbatim: text).lineLimit(1).truncationMode(.tail) }
            }
            .font(.callout)
            .foregroundStyle(.supportingText)
        }
    }

    /// The start time to the nearest second, with the duration below.
    private var timing: some View {
        VStack(alignment: .trailing, spacing: Layout.titleGap) {
            if let time = step.time { Text(Date(milliseconds: time), format: .dateTime.hour().minute().second()) }
            if let duration = step.duration, duration > 0 { Text(verbatim: durationText(duration)) }
        }
        .font(.callout.monospacedDigit())
        .foregroundStyle(.supportingText)
        .fixedSize()
    }
}

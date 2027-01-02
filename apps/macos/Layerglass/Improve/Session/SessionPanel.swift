// The detail column on the right of the session page shows a step's command and output, a full message, every change to
// a file, or a rule as it was at the time. It reads the content from the record only when opened.
import SwiftUI

/// The buttons at the top of the column and the content below. Reading starts at the top when the item changes.
struct SessionPanel: View {
    @Bindable var session: OpenedSession
    let layout: DetailLayout
    @Environment(ImproveModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            PanelBar(
                back: nil, filled: layout.filling($session.filled), squeezed: $session.squeezed,
                close: { session.panel = nil }
            ) {
                Spacer()
            }
            if let item = session.panel, let source = session.source {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: Layout.headerGap) { content(item, source) }
                        .lineSpacing(Layout.proseLineSpacing)
                        .id(session.panelRevision)
                        .padding(.horizontal, Layout.panelPadding)
                        .padding(.bottom, Layout.panelPadding)
                }
                .id(item)
                .modifier(layout)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color.page)
    }

    /// Chooses the display according to the item's kind.
    @ViewBuilder private func content(_ item: SessionPanelItem, _ source: OpenSession) -> some View {
        switch item {
        case .words(let turn):
            let words = session.detail?.turns.first { $0.number == turn }
            PanelHeading(title: words?.speaker.label ?? "", note: words?.time.map { Date(milliseconds: $0).formatted(.sessionTime) })
            LoadedParts(markdown: false) { [revision = session.messageVersions[turn]] in [try source.message(turn, revision: revision)] }
        case .step(let number):
            if let step = session.step(number) {
                StepDetail(step: step, source: source) { model.open($0) }
            }
        case .file(let index):
            if let detail = session.detail, detail.files.indices.contains(Int(index)) {
                FileChanges(index: index, file: detail.files[Int(index)], turns: detail.turns, source: source, jump: session.jump)
            }
        case .rule(let number):
            if let rule = session.detail?.rules.first(where: { $0.number == number }) {
                PanelHeading(title: rule.path, note: note(rule))
                LoadedParts(labelled: false) { [try source.ruleText(rule: number)] }
            }
        }
    }

    /// When the rule loaded and whether it matches the current file.
    private func note(_ rule: SessionRule) -> String {
        let time = rule.time.map { Date(milliseconds: $0).formatted(.sessionTime) }
        return [time.map { String(localized: "Loaded \($0)") }, rule.now.label].compactMap(\.self).joined(separator: " · ")
    }
}

/// The detail title and the line of explanation below it.
private struct PanelHeading: View {
    let title: String
    var note: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            Text(verbatim: title)
                .font(.title2.weight(.semibold))
                .textSelection(.enabled)
            if let note, !note.isEmpty {
                Text(verbatim: note).font(.callout).foregroundStyle(.supportingText).textSelection(.enabled)
            }
        }
    }
}

/// A step's facts, content, and the hooks it triggered. The title identifies the file or query directly.
private struct StepDetail: View {
    let step: SessionStep
    let source: OpenSession
    /// Opens the subagent's session.
    let openSession: (String) -> Void
    @State private var details: StepDetails?

    /// Lets users view a subagent's timeline when it has its own session.
    var body: some View {
        PanelHeading(title: step.panelTitle, note: note)
        if let details {
            let facts = facts(details)
            if !facts.isEmpty {
                FactsCard {
                    ForEach(facts.indices, id: \.self) { index in
                        FactRow(label: facts[index].label) { Text(verbatim: facts[index].value).textSelection(.enabled) }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("panel:facts")
            }
        } else {
            ProgressView().controlSize(.small)
                .task {
                    let found = await inBackground { [source, step] in try? source.details(step: step.number) }
                    if let found { details = found ?? StepDetails(facts: [], hooks: []) }
                }
        }
        if let subagent = step.subagent {
            Button("Open the subagent’s session") { openSession(subagent) }
                .textAction()
                .accessibilityIdentifier("panel:subagent")
        }
        if step.hasContent {
            ExpandableParts { [source, step] whole in try source.parts(for: step, whole: whole) }
        }
        if let hooks = details?.hooks, !hooks.isEmpty { HookRunList(runs: hooks) }
    }

    /// Shows the kind and the tool's own term, skipping duplicates and terms already in the title.
    private var note: String {
        let names = [step.kind.label, step.tool].filter { !$0.isEmpty && $0 != step.panelTitle }
        return (names.first == names.last ? Array(names.prefix(1)) : names).joined(separator: " · ")
    }

    /// Lists the time, duration, and outcome first, then the remaining facts in record order.
    private func facts(_ details: StepDetails) -> [SessionFact] {
        let started = step.time.map { Date(milliseconds: $0) }
        let duration = step.duration.flatMap { $0 > 0 ? $0 : nil }
        let ended = started.flatMap { start in duration.map { start.addingTimeInterval(Double($0) / 1000) } }
        let time = Date.FormatStyle.dateTime.month().day().hour().minute().second()
        let facts = [
            SessionFact(ended == nil ? String(localized: "Time") : String(localized: "Started"), started?.formatted(time)),
            SessionFact(String(localized: "Ended"), ended?.formatted(time)),
            SessionFact(String(localized: "Duration"), duration.map(durationText)),
            SessionFact(String(localized: "Result"), outcome),
        ]
        return facts.compactMap(\.self) + details.facts.compactMap(\.fact)
    }

    /// For actions, show the status or "Finished" followed by any recorded exit code. For other steps, show the status
    /// only if it differs from `done`.
    private var outcome: String? {
        switch step.kind {
        case .thinking, .reply, .compaction, .modelChange, .interruption, .serviceError, .notice: return step.status.label
        case .read, .search, .edit, .command, .web, .mcp, .subagent, .other, .hook:
            let code = step.exitCode.map { String(localized: "Exit code \($0)") }
            return [step.status.label ?? String(localized: "Finished"), code].compactMap(\.self).joined(separator: " · ")
        }
    }
}

/// The hooks triggered by an action, including each event, command, result, and output.
private struct HookRunList: View {
    let runs: [HookRun]

    var body: some View {
        SectionLabel(text: "Hooks").padding(.top, Layout.rowSpacing)
        ForEach(runs.indices, id: \.self) { index in
            let run = runs[index]
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                    Text(verbatim: run.event).fontWeight(.medium)
                    Spacer(minLength: 0)
                    if let label = label(run) { SessionTag(text: label, tint: run.status.tint) }
                    if let duration = run.duration, duration > 0 {
                        Text(verbatim: durationText(duration)).font(.callout.monospacedDigit()).foregroundStyle(.supportingText)
                    }
                }
                if !run.command.isEmpty { Text(verbatim: run.command).font(.callout.monospaced()) }
                if !run.output.isEmpty {
                    Text(verbatim: run.output).font(.callout.monospaced()).foregroundStyle(.supportingText)
                }
            }
            .textSelection(.enabled)
            .padding(.horizontal, Layout.cardPadding)
            .padding(.vertical, Layout.cardRowPadding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("panel:hook:\(index)")
        }
    }

    /// Shows the exit code on failure and indicates when a hook blocked the action.
    private func label(_ run: HookRun) -> String? {
        if run.status == .failed, let code = run.exitCode { return String(localized: "Exit code \(code)") }
        return run.status == .denied ? String(localized: "Blocked this operation") : run.status.label
    }
}

/// Every change to a file, with the message that prompted it.
private struct FileChanges: View {
    let index: UInt32
    let file: SessionFile
    let turns: [SessionTurn]
    let source: OpenSession
    let jump: (UInt32) -> Void
    @State private var steps: [SessionStep] = []

    /// Reads each change only as it scrolls into view because there may be hundreds.
    var body: some View {
        PanelHeading(title: file.path, note: String(localized: "\(file.steps.count) changes"))
            .task {
                let found = await inBackground { [source, index] in source.fileSteps(file: index) }
                if let found { steps = found }
            }
        ForEach(steps, id: \.number) { step in
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                VStack(alignment: .leading, spacing: Layout.titleGap) {
                    if let turn = turns.first(where: { $0.number == step.turn }), !turn.text.isEmpty {
                        Button {
                            jump(turn.number)
                        } label: {
                            Text(verbatim: turn.text).lineLimit(2)
                        }
                        .textAction().accessibilityIdentifier("file:turn:\(turn.number)")
                    }
                    if let time = step.time {
                        Text(Date(milliseconds: time), format: .dateTime.month().day().hour().minute())
                            .foregroundStyle(.supportingText)
                    }
                }
                .font(.callout)
                ExpandableParts(labelled: false) { [source, step, path = file.path] whole in
                    try source.parts(for: step, whole: whole).filter { $0.kind == .diff && $0.file == path }
                }
            }
            .padding(.top, Layout.rowSpacing)
        }
    }
}

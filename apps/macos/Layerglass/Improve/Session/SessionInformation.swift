// Session information comes from statistics collected after reading the entire record. Key figures appear at the top,
// followed by groups organized by topic. Each group spans a full row, with names aligned along the same edge.
import SwiftUI

/// Shows key figures, activity, usage, configuration used, subagents, execution environment, location, and the record
/// itself. Omits the entire row for anything missing from the record.
struct SessionInformation: View {
    let detail: SessionDetail
    @Environment(ImproveModel.self) private var model
    private var info: SessionInfo { detail.info }
    private var summary: SessionSummary { detail.summary }

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            SessionFigures(summary: summary, info: info)
            InfoGroup(title: String(localized: "Activity"), facts: activity)
            InfoGroup(title: String(localized: "Token usage"), facts: usage)
            if !info.used.isEmpty || !info.servers.isEmpty { configuration }
            if !detail.subagents.isEmpty { subagents }
            InfoGroup(title: String(localized: "Execution"), facts: execution)
            whereabouts
            InfoGroup(title: String(localized: "Record"), facts: record)
        }
    }

    private var activity: [SessionFact] {
        let operations = info.tally.operations
        return [
            SessionFact(String(localized: "Started"), summary.started.map { Date(milliseconds: $0).formatted(.sessionTime) }),
            SessionFact(String(localized: "Ended"), summary.lastActive.map { Date(milliseconds: $0).formatted(.sessionTime) }),
            SessionFact(String(localized: "Time spent working"), info.working.flatMap { $0 > 0 ? durationText($0) : nil }),
            SessionFact(String(localized: "Operations"), operations.joined(separator: " · ")),
            SessionFact(String(localized: "Interruptions"), Self.count(info.interruptions)),
            SessionFact(String(localized: "Context compactions"), Self.count(info.compactions)),
            SessionFact(String(localized: "Service errors"), Self.count(info.serviceErrors)),
        ].compactMap(\.self)
    }

    /// Lists each identifiable model separately and groups the rest on one line. Adds a total for multiple rows. Costs
    /// are recorded in millionths of a US dollar to preserve precision even for tiny amounts.
    private var usage: [SessionFact] {
        var models = info.models.compactMap { model in
            model.tokens.flatMap { SessionFact(model.name, $0.parts.joined(separator: " · ")) }
        }
        let known = info.models.compactMap(\.tokens).reduce(TokenUse(input: 0, cached: 0, output: 0, thinking: nil), +)
        if !models.isEmpty, let rest = info.tokens?.remaining(after: known),
            let row = SessionFact(String(localized: "Model not recorded"), rest.parts.joined(separator: " · "))
        {
            models.append(row)
        }
        let total = models.count == 1 ? nil : info.tokens?.parts.joined(separator: " · ")
        let rest = [
            SessionFact(models.isEmpty ? String(localized: "Tokens") : String(localized: "All models"), total),
            SessionFact(String(localized: "Context"), info.context.map(Self.context)),
            SessionFact(String(localized: "Cost"), info.cost.map { costText($0, digits: 2...6) }),
        ]
        return models + rest.compactMap(\.self)
    }

    private var execution: [SessionFact] {
        // Don't repeat the model list if usage already includes every model.
        let models = info.models.contains { $0.tokens == nil } ? info.models.map(\.name) : []
        return [
            SessionFact(String(localized: "Tool"), model.place.tool.map(summary.toolVersion)),
            SessionFact(String(localized: "Opened from"), info.openedFrom),
            SessionFact(String(localized: "Configuration folder"), info.home),
            SessionFact(String(localized: "Provider"), info.provider),
            SessionFact(String(localized: "Models"), info.models.isEmpty ? summary.model : models.joined(separator: "\n")),
            SessionFact(String(localized: "Reasoning effort"), info.efforts.joined(separator: "\n")),
            SessionFact(String(localized: "Permission mode"), info.permissions.joined(separator: "\n")),
        ].compactMap(\.self)
    }

    private var location: [SessionFact] {
        [
            SessionFact(String(localized: "Project folder"), summary.folder),
            SessionFact(String(localized: "Git branch"), summary.branch),
            SessionFact(String(localized: "Commit"), info.commit),
            SessionFact(String(localized: "Repository"), info.repository),
            SessionFact(String(localized: "Pull requests"), info.links.joined(separator: "\n")),
        ].compactMap(\.self)
    }

    /// Where the session took place and how to resume it in the terminal.
    @ViewBuilder private var whereabouts: some View {
        let facts = location
        if !facts.isEmpty || info.resume != nil {
            InfoGroup(title: String(localized: "Location")) {
                if let command = info.resume {
                    InfoRow(label: String(localized: "Continue in Terminal")) {
                        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                            Text(verbatim: command).monospaced().textSelection(.enabled)
                            CopyButton(title: Text("Copy command")) { command }
                                .labelStyle(.iconOnly).buttonStyle(.borderless).foregroundStyle(.supportingText)
                                .help("Copy command").accessibilityIdentifier("session:resume")
                        }
                    }
                }
                InfoRows(facts: facts)
            }
        }
    }

    private var record: [SessionFact] {
        let unreadable = UInt64(detail.unknownRecords) + UInt64(detail.damagedRecords)
        return [
            SessionFact(String(localized: "Session ID"), info.nativeId),
            SessionFact(String(localized: "Size"), summary.size.map(sizeText)),
            SessionFact(String(localized: "Unreadable records"), unreadable > 0 ? unreadable.formatted() : nil),
        ].compactMap(\.self)
    }

    /// Shows which skills, servers, subagents, and hooks the session actually used, how often it used each, and which
    /// servers it couldn't use.
    private var configuration: some View {
        InfoGroup(title: String(localized: "Configuration used")) {
            ForEach(UsedKind.allCases, id: \.self) { kind in
                let items = info.used.filter { $0.kind == kind }
                if !items.isEmpty {
                    InfoRow(label: kind.label) {
                        ForEach(items.indices, id: \.self) { index in
                            let item = items[index]
                            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                                // Hooks take their names from commands, which can be long.
                                Text(verbatim: item.name).lineLimit(2).truncationMode(.middle)
                                    .textSelection(.enabled).help(item.name)
                                Text(verbatim: item.uses).foregroundStyle(.supportingText).fixedSize()
                            }
                        }
                    }
                }
            }
            if !info.servers.isEmpty {
                InfoRow(label: String(localized: "Unavailable MCP servers")) {
                    ForEach(info.servers.indices, id: \.self) { index in
                        let server = info.servers[index]
                        let reason = server.needsSignIn ? String(localized: "Needs sign-in") : String(localized: "Couldn’t connect")
                        Text(verbatim: [server.name, reason, server.detail].filter { !$0.isEmpty }.joined(separator: " · "))
                            .textSelection(.enabled)
                    }
                }
            }
        }
    }

    /// Clicking a row opens the subagent's own session.
    private var subagents: some View {
        InfoGroup(title: String(localized: "Subagents")) {
            ForEach(detail.subagents, id: \.id) { row in
                let count = row.counts.map { String(localized: "\($0.operations) operations") }
                let facts = [row.model, row.timeRange, count].compactMap(\.self)
                Button {
                    model.open(row.id)
                } label: {
                    HStack(spacing: Layout.headerGap) {
                        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                            Text(verbatim: row.name).lineLimit(2)
                            if !facts.isEmpty {
                                Text(verbatim: facts.joined(separator: " · ")).font(.callout).foregroundStyle(.supportingText)
                            }
                        }
                        .multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                        ForwardArrow()
                    }
                    .padding(.horizontal, Layout.cardPadding)
                    .padding(.vertical, Layout.rowSpacing)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain).clickableRow()
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("session:\(row.title)")
            }
        }
    }

    /// Omits events that never occurred.
    private static func count(_ value: UInt32) -> String? { value > 0 ? value.formatted() : nil }

    private static func context(_ use: ContextUse) -> String {
        guard let limit = use.limit, limit > 0 else { return use.used.formatted() }
        let share = (Double(use.used) / Double(limit)).formatted(.percent.precision(.fractionLength(0)))
        return String(localized: "\(use.used.formatted()) of \(limit.formatted()) (\(share))")
    }
}

/// The amount in millionths of a US dollar.
private func costText(_ cost: UInt64, digits: ClosedRange<Int>) -> String {
    (Decimal(cost) / 1_000_000).formatted(.currency(code: "USD").precision(.fractionLength(digits)))
}

extension UsedKind: CaseIterable {
    public static let allCases: [Self] = [.skill, .mcpServer, .subagent, .hook]

    fileprivate var label: String {
        switch self {
        case .skill: String(localized: "Skills")
        case .mcpServer: String(localized: "MCP servers")
        case .subagent: String(localized: "Subagents")
        case .hook: String(localized: "Hooks")
        }
    }
}

extension UsedItem {
    fileprivate var uses: String {
        let count = String(localized: "\(count) uses")
        return failures > 0 ? "\(count) · \(String(localized: "\(failures) failed"))" : count
    }
}

/// Key figures at a glance, including duration, message count, work done, changes, and usage.
private struct SessionFigures: View {
    private struct Figure {
        let label: String
        let value: String
        var note: String?
    }

    let summary: SessionSummary
    let info: SessionInfo

    var body: some View {
        let figures = figures
        let column = GridItem(.adaptive(minimum: Layout.figureMinWidth), spacing: Layout.cardPadding, alignment: .topLeading)
        LazyVGrid(columns: [column], alignment: .leading, spacing: Layout.cardPadding) {
            ForEach(figures.indices, id: \.self) { index in
                let figure = figures[index]
                VStack(alignment: .leading, spacing: Layout.titleGap) {
                    Text(verbatim: figure.label).font(.callout.weight(.medium)).foregroundStyle(.supportingText)
                    Text(verbatim: figure.value).font(.title2.weight(.semibold).monospacedDigit())
                        .lineLimit(2).minimumScaleFactor(0.85).fixedSize(horizontal: false, vertical: true)
                    if let note = figure.note { Text(verbatim: note).font(.callout).foregroundStyle(.supportingText) }
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding(Layout.cardPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.card, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("session:figures")
    }

    private var figures: [Figure] {
        var figures: [Figure] = []
        if let start = summary.started, let end = summary.lastActive, start < end {
            figures.append(Figure(label: String(localized: "Duration"), value: durationText(UInt64(end - start))))
        }
        if let counts = summary.counts {
            figures.append(Figure(label: String(localized: "Your messages"), value: counts.messages.formatted()))
            let failed = counts.failures > 0 ? String(localized: "\(counts.failures) failed") : nil
            figures.append(Figure(label: String(localized: "Operations"), value: counts.operations.formatted(), note: failed))
            let lines = max(info.added, info.removed) > 0 ? "+\(info.added.formatted()) −\(info.removed.formatted())" : nil
            figures.append(Figure(label: String(localized: "Files changed"), value: counts.changedFiles.formatted(), note: lines))
        }
        if let tokens = info.tokens {
            let total = tokens.total.formatted(.number.notation(.compactName))
            let output = tokens.output.formatted(.number.notation(.compactName))
            figures.append(Figure(label: String(localized: "Tokens"), value: total, note: String(localized: "\(output) output")))
        }
        if let cost = info.cost { figures.append(Figure(label: String(localized: "Cost"), value: costText(cost, digits: 2...2))) }
        return figures
    }
}

/// A group of information whose heading also serves as an accessibility entry point.
private struct InfoGroup<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    var body: some View {
        Card {
            Text(verbatim: title).font(.headline)
                .accessibilityAddTraits(.isHeader).accessibilityIdentifier("session:info:\(title)")
        } content: {
            content
        }
    }
}

extension InfoGroup where Content == InfoRows {
    /// Hides the entire group when it has no items.
    init?(title: String, facts: [SessionFact]) {
        guard !facts.isEmpty else { return nil }
        self.init(title: title) { InfoRows(facts: facts) }
    }
}

/// A sequence of text rows.
private struct InfoRows: View {
    let facts: [SessionFact]

    var body: some View {
        ForEach(facts.indices, id: \.self) { index in
            InfoRow(label: facts[index].label) { Text(verbatim: facts[index].value).textSelection(.enabled) }
        }
    }
}

/// Shows names on the left and values on the right. Within a group, names have a fixed width so values line up.
private struct InfoRow<Value: View>: View {
    let label: String
    @ViewBuilder let value: Value
    @Environment(\.isNarrowPage) private var narrow

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.headerGap) {
            Text(verbatim: label)
                .foregroundStyle(.supportingText)
                .frame(width: narrow ? Layout.nameColumnWidth * Layout.narrowColumnRatio : Layout.nameColumnWidth, alignment: .leading)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) { value }
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, Layout.cardPadding)
        .padding(.vertical, Layout.rowSpacing)
    }
}

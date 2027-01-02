// Formats session counts, times, and kinds for display. The string catalog supplies all interface text in English and
// Chinese.
import SwiftUI

extension Date {
    /// The core reports all timestamps in milliseconds since the Unix epoch.
    init(milliseconds: Int64) { self.init(timeIntervalSince1970: Double(milliseconds) / 1000) }
}

extension FormatStyle where Self == Date.FormatStyle {
    /// Uses the same local date format for full timestamps in session headers, usage, and loaded rules.
    static var sessionTime: Self { Self(date: .abbreviated, time: .shortened) }
}

/// Shows durations below one second in milliseconds and durations from one to under ten seconds to the nearest tenth.
/// Uses at most two units for longer durations.
func durationText(_ milliseconds: UInt64) -> String {
    // Numbers in a record can be enormous. Clamp them to a range that's safe for arithmetic first.
    let milliseconds = min(milliseconds, UInt64(Int64.max))
    let duration = Duration.milliseconds(Int64(milliseconds))
    if milliseconds < 1_000 { return duration.formatted(.units(allowed: [.milliseconds], width: .narrow)) }
    let tenths = (milliseconds + 50) / 100
    if tenths < 100, tenths % 10 != 0 {
        return duration.formatted(.units(allowed: [.seconds], width: .narrow, fractionalPart: .show(length: 1)))
    }
    return duration.formatted(.units(allowed: [.days, .hours, .minutes, .seconds], width: .narrow, maximumUnitCount: 2))
}

/// Formats file and record sizes in the same units as Finder.
func sizeText(_ bytes: UInt64) -> String { Int64(clamping: bytes).formatted(.byteCount(style: .file)) }

/// Computes or reads a value in the background and returns `nil` if the user has left. The work checks
/// `Task.isCancelled` to decide whether to stop early.
func inBackground<Value: Sendable>(_ work: @escaping @Sendable () -> Value) async -> Value? {
    let task = Task.detached(priority: .userInitiated) { work() }
    let value = await withTaskCancellationHandler {
        await task.value
    } onCancel: {
        task.cancel()
    }
    return Task.isCancelled ? nil : value
}

/// Strips inline code backticks when displaying the title, which often comes from the first message. Indicates when
/// there's no title.
func sessionName(_ title: String) -> String {
    let name = title.replacing("`", with: "")
    return name.isEmpty ? String(localized: "Untitled session") : name
}

extension SessionSummary {
    /// The name shared by the list, page header, and window title.
    var name: String { sessionName(title) }

    /// Shows the latest model, subagent count, and size on the second line of the list row, omitting missing
    /// information.
    var facts: String {
        [model, subagents > 0 ? String(localized: "\(subagents) subagents") : nil, size.map(sizeText)]
            .compactMap(\.self).joined(separator: " · ")
    }
}

extension RunStep {
    /// What the tool is doing, such as "Read ~/.claude/CLAUDE.md".
    var text: String { [kind.label, title].filter { !$0.isEmpty }.joined(separator: " ") }
}

extension StepTally {
    /// Counts each kind of action and omits zero counts.
    var operations: [String] {
        var parts: [String] = []
        if edits > 0 { parts.append(String(localized: "\(edits) edits")) }
        if commands > 0 { parts.append(String(localized: "\(commands) commands")) }
        if reads > 0 { parts.append(String(localized: "\(reads) reads")) }
        if searches > 0 { parts.append(String(localized: "\(searches) searches")) }
        if mcp > 0 { parts.append(String(localized: "\(mcp) MCP calls")) }
        if web > 0 { parts.append(String(localized: "\(web) web requests")) }
        if subagents > 0 { parts.append(String(localized: "\(subagents) subagents")) }
        if other > 0 { parts.append(String(localized: "\(other) other operations")) }
        return parts
    }
}

extension SessionTurn {
    /// Summarizes what the agent did after this message, for example "5 edits · 4 commands · 1 failed · 5m". Omits the
    /// reply count because the start of the reply is already visible above. Shows the thought count only when thinking
    /// was the sole activity.
    var summary: String {
        var parts = tally.operations
        if parts.isEmpty, reply.isEmpty, tally.thinking > 0 { parts.append(String(localized: "\(tally.thinking) thoughts")) }
        if tally.failures > 0 { parts.append(String(localized: "\(tally.failures) failed")) }
        if let duration, duration > 0 { parts.append(durationText(duration)) }
        return parts.joined(separator: " · ")
    }
}

extension TokenUse {
    /// All input and output tokens.
    var total: UInt64 { [cached, output].reduce(input, Self.sum) }

    static func + (left: Self, right: Self) -> Self {
        Self(
            input: sum(left.input, right.input), cached: sum(left.cached, right.cached), output: sum(left.output, right.output),
            thinking: left.thinking.map { sum($0, right.thinking ?? 0) } ?? right.thinking)
    }

    /// Returns the remainder after subtracting `known`, or `nil` for an exact match.
    func remaining(after known: Self) -> Self? {
        func rest(_ all: UInt64, _ part: UInt64) -> UInt64 { all > part ? all - part : 0 }
        let left = Self(
            input: rest(input, known.input), cached: rest(cached, known.cached), output: rest(output, known.output),
            thinking: thinking.map { rest($0, known.thinking ?? 0) })
        return left.total > 0 ? left : nil
    }

    /// Adds two values and caps the result at the maximum on overflow.
    private static func sum(_ left: UInt64, _ right: UInt64) -> UInt64 {
        let (value, overflow) = left.addingReportingOverflow(right)
        return overflow ? .max : value
    }

    /// Breaks down usage and omits thinking when the tool doesn't record it separately.
    var parts: [String] {
        [
            String(localized: "\(input.formatted()) input"), String(localized: "\(cached.formatted()) cached"),
            String(localized: "\(output.formatted()) output"),
            thinking.map { String(localized: "\($0.formatted()) for thinking") },
        ].compactMap(\.self)
    }
}

extension Speaker {
    /// Who sent the message.
    var label: String {
        switch self {
        case .user: String(localized: "You")
        case .interjection: String(localized: "You, while it was working")
        case .answer: String(localized: "Your answer")
        case .agent: String(localized: "Another agent")
        case .automatic: String(localized: "Added automatically")
        case .unknown: String(localized: "Unknown source")
        }
    }

    var symbol: String {
        switch self {
        case .user, .interjection, .answer: "person.crop.circle.fill"
        case .agent: "person.2.circle"
        case .automatic: "gearshape.circle"
        case .unknown: "questionmark.circle"
        }
    }
}

extension StepKind {
    /// The kind of step.
    var label: String {
        switch self {
        case .thinking: String(localized: "Thinking")
        case .reply: String(localized: "Reply")
        case .read: String(localized: "Read")
        case .search: String(localized: "Search")
        case .edit: String(localized: "Edit")
        case .command: String(localized: "Command")
        case .web: String(localized: "Web")
        case .mcp: "MCP"
        case .subagent: String(localized: "Subagent")
        case .other: String(localized: "Other tool")
        case .compaction: String(localized: "Context compacted")
        case .modelChange: String(localized: "Model changed")
        case .interruption: String(localized: "You interrupted")
        case .serviceError: String(localized: "Service error")
        case .hook: String(localized: "Hook")
        case .notice: String(localized: "Notice")
        }
    }

    var symbol: String {
        switch self {
        case .thinking: "brain"
        case .reply: "text.bubble"
        case .read: "doc.text"
        case .search: "magnifyingglass"
        case .edit: "pencil"
        case .command: "terminal"
        case .web: "globe"
        case .mcp: "powerplug"
        case .subagent: "person.2"
        case .other: "wrench.and.screwdriver"
        case .compaction: "rectangle.compress.vertical"
        case .modelChange: "arrow.triangle.2.circlepath"
        case .interruption: "hand.raised"
        case .serviceError: "exclamationmark.icloud"
        case .hook: "bolt"
        case .notice: "info.circle"
        }
    }
}

extension SessionStep {
    /// Uses only the kind as the title for commands, thoughts, and replies because the details show the full text.
    var panelTitle: String {
        switch kind {
        case .command, .thinking, .reply: kind.label
        case .read, .search, .edit, .web, .mcp, .subagent, .other, .hook, .compaction, .modelChange, .interruption,
            .serviceError, .notice:
            heading
        }
    }

    /// The step title. By default, an empty title falls back to the tool name, then the step kind. Flags thinking text
    /// missing from the record.
    var heading: String {
        switch kind {
        case .compaction, .interruption: kind.label
        case .modelChange: String(localized: "Switched to \(title)")
        case .thinking where !hasContent: String(localized: "Thinking, not included in the record")
        case .edit where files > 1: String(localized: "\(title) and \(files - 1) more")
        default: title.isEmpty ? (tool.isEmpty ? kind.label : tool) : title
        }
    }
}

extension StepStatus {
    /// An outcome that needs the user's attention, or `nil` for normal completion.
    var label: String? {
        switch self {
        case .done: nil
        case .failed: String(localized: "Failed")
        case .denied: String(localized: "Not allowed")
        case .interrupted: String(localized: "Interrupted")
        case .unfinished: String(localized: "No result recorded")
        }
    }

    /// The label color. Failures stand out the most.
    var tint: Color {
        switch self {
        case .failed: .red
        case .denied, .interrupted: .orange
        case .done, .unfinished: .secondary
        }
    }
}

extension TimelineFilter {
    /// The name in the filter menu.
    var label: String {
        switch self {
        case .all: String(localized: "Everything")
        case .thinking: String(localized: "Thinking")
        case .edits: String(localized: "Edits")
        case .commands: String(localized: "Commands")
        case .failures: String(localized: "Failures")
        }
    }
}

extension RuleNow {
    /// How the rule loaded during the session compares with the file now on disk.
    var label: String {
        switch self {
        case .same: String(localized: "Unchanged")
        case .changed: String(localized: "Changed since")
        case .missing: String(localized: "File no longer there")
        case .combined: String(localized: "Several files combined")
        }
    }
}

/// A small label on the right of a row.
struct SessionTag: View {
    let text: String
    var tint = Color.secondary

    /// Uses color only for the background to keep the text contrast readable.
    var body: some View {
        Text(verbatim: text)
            .font(.caption.weight(.medium))
            .lineLimit(1).truncationMode(.middle)
            .help(Text(verbatim: text))
            .padding(.horizontal, Layout.tagPadding)
            .padding(.vertical, Layout.titleGap)
            .background(tint.opacity(Layout.tagTint), in: Capsule())
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// Counts lines added and removed. Shows nothing when there are no changes.
struct LineChange: View {
    let added: UInt32
    let removed: UInt32

    /// Plus and minus signs convey the meaning, so the small text needs no color.
    var body: some View {
        if added > 0 || removed > 0 {
            HStack(spacing: Layout.tightSpacing) {
                if added > 0 { Text(verbatim: "+\(added)") }
                if removed > 0 { Text(verbatim: "−\(removed)") }
            }
            .font(.callout.monospacedDigit())
            .foregroundStyle(.supportingText)
            .fixedSize()
            .accessibilityElement()
            .accessibilityLabel(Text("\(added) lines added, \(removed) removed"))
        }
    }
}

extension View {
    /// One row of a card. Drawing rows separately lets long lists create only the visible portion. Only the top and
    /// bottom of the card have rounded corners.
    func cardSlice(first: Bool, last: Bool, fill: Color = .card) -> some View {
        padding(.top, first ? Layout.cardInset : 0)
            .padding(.bottom, last ? Layout.cardInset : 0)
            .background(
                fill,
                in: UnevenRoundedRectangle(
                    topLeadingRadius: first ? Layout.cardCornerRadius : 0, bottomLeadingRadius: last ? Layout.cardCornerRadius : 0,
                    bottomTrailingRadius: last ? Layout.cardCornerRadius : 0, topTrailingRadius: first ? Layout.cardCornerRadius : 0)
            )
    }
}

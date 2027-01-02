// Formats a step's outcome and facts as a single line in the timeline and individual entries in the detail column.
import Foundation

/// An entry in the detail column with its name on the left and value on the right.
struct SessionFact: Equatable {
    let label: String
    let value: String

    /// Omits facts missing from the record.
    init?(_ label: String, _ value: String?) {
        guard let value, !value.isEmpty else { return nil }
        self.label = label
        self.value = value
    }
}

extension StepFact {
    /// The results shown directly in the row. Other facts appear only in the detail column.
    fileprivate var brief: String? {
        switch self {
        case .timedOut: String(localized: "Timed out")
        case .background: String(localized: "Continues in the background")
        case .exitMeaning(let text): text
        case .lines(let first, let count, let total): Self.range(first, count, total)
        case .found(let matches, let files): Self.found(matches, files)
        case .truncated: String(localized: "Only the first results")
        case .http(let code, let text): Self.status(code, text)
        case .size(let bytes): sizeText(bytes)
        case .agent(let name): name
        case .operations(let count): String(localized: "\(count) operations")
        case .context(let before, let after): Self.context(before, after)
        case .automatic(let on): on ? String(localized: "Automatic") : String(localized: "Requested by you")
        case .retry(let attempt, let limit): Self.retry(attempt, limit)
        case .purpose, .folder, .timeLimit, .sandbox, .savedOutput, .server, .model, .tokens: nil
        }
    }

    /// The name and value in the detail column.
    var fact: SessionFact? {
        switch self {
        case .purpose(let text): SessionFact(String(localized: "Purpose"), text)
        case .folder(let path): SessionFact(String(localized: "Working folder"), path)
        case .timeLimit(let ms): SessionFact(String(localized: "Time limit"), durationText(ms))
        case .timedOut: SessionFact(String(localized: "Reason it stopped"), String(localized: "Timed out"))
        case .background: SessionFact(String(localized: "Runs"), String(localized: "Continues in the background"))
        case .sandbox(let on): SessionFact(String(localized: "Sandbox"), on ? String(localized: "On") : String(localized: "Off"))
        case .savedOutput(let path): SessionFact(String(localized: "Full output"), path)
        case .exitMeaning(let text): SessionFact(String(localized: "Meaning"), text)
        case .lines(let first, let count, let total): SessionFact(String(localized: "Read"), Self.range(first, count, total))
        case .found(let matches, let files): SessionFact(String(localized: "Found"), Self.found(matches, files))
        case .truncated: SessionFact(String(localized: "Shown results"), String(localized: "Only the first results"))
        case .http(let code, let text): SessionFact(String(localized: "Response"), Self.status(code, text))
        case .size(let bytes): SessionFact(String(localized: "Size"), sizeText(bytes))
        case .server(let name): SessionFact(String(localized: "MCP server"), name)
        case .agent(let name): SessionFact(String(localized: "Subagent"), name)
        case .model(let name): SessionFact(String(localized: "Model"), name)
        case .tokens(let count): SessionFact(String(localized: "Tokens"), count.formatted())
        case .operations(let count): SessionFact(String(localized: "Operations"), count.formatted())
        case .context(let before, let after): SessionFact(String(localized: "Context"), Self.context(before, after))
        case .automatic(let on):
            SessionFact(String(localized: "Trigger"), on ? String(localized: "Automatic") : String(localized: "Requested by you"))
        case .retry(let attempt, let limit): SessionFact(String(localized: "Retry"), Self.retry(attempt, limit))
        }
    }

    private static func range(_ first: UInt32, _ count: UInt32, _ total: UInt32?) -> String {
        guard count > 0 else { return String(localized: "Empty") }
        let (from, to) = (first.formatted(), (first.addingReportingOverflow(count - 1).partialValue).formatted())
        if let total { return String(localized: "Lines \(from)–\(to) of \(total.formatted())") }
        return String(localized: "Lines \(from)–\(to)")
    }

    private static func found(_ matches: UInt32?, _ files: UInt32?) -> String? {
        switch (matches, files) {
        case (0, _), (nil, 0): String(localized: "No matches")
        case (let matches?, let files?):
            [String(localized: "\(matches) matches"), String(localized: "\(Int(files)) files")].joined(separator: " · ")
        case (let matches?, nil): String(localized: "\(matches) matches")
        case (nil, let files?): String(localized: "\(Int(files)) files")
        case (nil, nil): nil
        }
    }

    private static func status(_ code: UInt32, _ text: String) -> String {
        [String(code), text].filter { !$0.isEmpty }.joined(separator: " ")
    }

    private static func context(_ before: UInt64, _ after: UInt64?) -> String {
        guard let after else { return String(localized: "\(before.formatted()) tokens") }
        return String(localized: "\(before.formatted()) → \(after.formatted()) tokens")
    }

    private static func retry(_ attempt: UInt32, _ limit: UInt32?) -> String {
        guard let limit else { return String(localized: "Attempt \(attempt.formatted())") }
        return String(localized: "Attempt \(attempt.formatted()) of \(limit.formatted())")
    }
}

extension SessionStep {
    /// Whether this kind of step shows a result in the row. Thinking and reply text already appear in the title.
    var writesResult: Bool {
        switch kind {
        case .thinking, .reply, .modelChange, .interruption: false
        case .read, .search, .edit, .command, .web, .mcp, .subagent, .other, .hook, .compaction, .serviceError, .notice: true
        }
    }

    /// Actions of this kind always produce a result when finished, so the row reserves space until it loads.
    var expectsResult: Bool {
        switch kind {
        case .read, .search, .command, .web, .mcp, .subagent, .other, .hook: true
        case .edit: status != .done
        case .thinking, .reply, .compaction, .modelChange, .interruption, .serviceError, .notice: false
        }
    }

    /// Returns a one-line result such as "Lines 1–200 of 340" or "3 passed · 38 lines". Returns an empty string when
    /// there's nothing to show.
    func result(_ preview: StepPreview) -> String {
        var parts = preview.facts.compactMap(\.brief)
        // For file reads, show the number of lines read because the first line of the file doesn't describe the
        // outcome.
        let wrote = kind == .read && status == .done
        if !wrote, !preview.line.isEmpty { parts.append(preview.line) }
        if preview.lines > (wrote ? 0 : 1), !preview.facts.contains(where: \.countsLines) {
            parts.append(String(localized: "\(preview.lines) lines"))
        }
        if parts.isEmpty, preview.lines == 0, expectsResult, status == .done { return String(localized: "No output") }
        // Some tools use the subagent's name as the title. Don't repeat it below.
        return parts.filter { $0 != title }.joined(separator: " · ")
    }

    /// Shows the exit code for a failed command because it's more useful than "Failed".
    var outcomeLabel: String? {
        if status == .failed, let exitCode { return String(localized: "Exit code \(exitCode)") }
        return status.label
    }
}

extension StepFact {
    /// Whether the line or match count is already shown, making a separate output line count unnecessary.
    fileprivate var countsLines: Bool {
        switch self {
        case .lines, .found: true
        case .purpose, .folder, .timeLimit, .timedOut, .background, .sandbox, .savedOutput, .exitMeaning,
            .truncated, .http, .size, .server, .agent, .model, .tokens, .operations, .context, .automatic, .retry:
            false
        }
    }
}

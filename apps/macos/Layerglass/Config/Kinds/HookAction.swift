// The hook action details to display. Claude Code and Codex items carry a complete `Hook`. For tools whose
// configuration comes from files, the same information is part of a declaration. Lists, details and search all use this
// representation to stay consistent across the seven tools.

import Foundation

/// A hook action's triggering event, what it matches and what it runs.
struct HookAction {
    /// The event name as written in the file.
    let event: String
    /// The match condition, or `nil` if omitted.
    let matcher: String?
    /// The action type, such as `command`.
    let handler: String
    /// What the action runs, with secrets already masked.
    let runs: String
    /// The first line of what the action runs, or an empty string if omitted. The list has room for only one line, so
    /// it uses just the beginning of long commands.
    let headline: String
    /// Files mentioned in what the action runs.
    let uses: [Use]
    /// The description in the file, or `nil` if omitted.
    var description: String? = nil

    /// Whether the hook is a named folder. Its handler file runs the hook, which has no match condition.
    /// <https://docs.openclaw.ai/automation/hooks>
    var isFolder: Bool { handler == "module" }

    /// The event name followed by any match condition, as in `PreToolUse · Bash`. An empty condition matches
    /// everything, just like an omitted one. <https://code.claude.com/docs/en/hooks>
    var place: String {
        guard let matcher, !matcher.isEmpty else { return event }
        return "\(event) · \(matcher)"
    }

    /// Returns the name of the script the command references. The list and detail view use it as the title. Returns
    /// `nil` if the command doesn't name a file.
    func script(index: ReportIndex) -> String? {
        switch KindSections.hookLead(uses, fileName: { index.files[$0]?.name }) {
        case .file(let name), .missing(let name): name
        case .command: nil
        }
    }
}

extension Item {
    /// The hook action's contents if this item is a hook action, or `nil` otherwise.
    var hookAction: HookAction? {
        switch detail {
        case .hook(let hook):
            HookAction(
                event: hook.event, matcher: hook.matcher, handler: hook.handler, runs: hook.runs,
                headline: hook.runs.isEmpty ? "" : name, uses: hook.uses)
        case .declaration(let fact):
            fact.hook.map {
                HookAction(
                    event: $0.event, matcher: $0.matcher, handler: $0.handler, runs: $0.runs,
                    headline: $0.runs.split(whereSeparator: \.isNewline).first.map { String($0.prefix(200)) } ?? "",
                    uses: fact.uses, description: fact.description)
            }
        default: nil
        }
    }
}

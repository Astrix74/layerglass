// Groups hooks in official documentation order. The catalog's description of when the event occurs serves as the group
// name, with the configured event name alongside it. Each row shows one handler's target, match and source. The full
// command and other fields appear in details.

import Foundation

extension KindSections {
    /// Groups hook actions in `items` in the official order for `tool`. Uses `kind` to keep section IDs unique on the
    /// page and `index` to look up each row's filename and source plugin.
    static func hooks(_ items: [Item], kind: KindId, tool: ToolId, index: ReportIndex) -> [ListSection] {
        // The event that triggers this handler.
        let event = { (item: Item) -> String in item.hookAction?.event ?? "" }
        var written: [String] = []
        for item in items where !written.contains(event(item)) {
            written.append(event(item))
        }
        let documented = tool.hookEvents
        let events =
            documented.map(\.name).filter(written.contains)
            + written.filter { name in !documented.contains { $0.name == name } }
        return events.map { name in
            let timing = documented.first { $0.name == name }?.sentence?.current
            return ListSection(
                id: "\(kind).\(name)", title: timing ?? name, hookEvent: timing == nil ? nil : name,
                rows: items.filter { event($0) == name }.map { item in
                    .item(hookRow(item, index: index))
                })
        }
    }

    /// Builds a row from the masked hook target. For commands, prefers a filename, then the first line, then the action
    /// type. Folder hooks use the item name. Status labels come from the hook or declaration.
    private static func hookRow(_ item: Item, index: ReportIndex) -> ItemRow {
        guard let hook = item.hookAction else { return ItemRow(id: item.id, name: item.name) }
        let (type, symbol) = handlerLabel(hook.handler)
        let action = hook.isFolder ? hook.runs : type
        let match: String?
        // Claude Code and Codex treat an omitted matcher, an empty string and * as unrestricted. Show the configured
        // matcher even though individual events may ignore it. Handler fields such as `if` remain available in details.
        // See "Matcher patterns" in the Claude Code Hooks documentation and hooks/src/engine/matcher.rs in Codex.
        if hook.isFolder {
            match = nil
        } else if let matcher = hook.matcher, !matcher.isEmpty, matcher != "*" {
            match = String(localized: "Configured matcher \(matcher)")
        } else {
            match = String(localized: "Any match value")
        }
        let command = hook.script(index: index) ?? (hook.headline.isEmpty ? action : hook.headline)
        let name = hook.isFolder ? item.name : command
        let standing = standing(of: item, index: index)
        return ItemRow(
            id: item.id, name: name, hint: hook.description,
            tags: [standing.tag].compactMap(\.self),
            hook: HookRowFacts(
                match: match, action: action, symbol: symbol, source: standing.source, activation: standing.activation),
            mono: !hook.isFolder && name != action, off: standing.off)
    }

    /// Where an action comes from and whether it's in use.
    private struct HookStanding {
        var source: String
        /// The reason the action doesn't run as usual.
        var tag: RowTag? = nil
        /// Dims the hook name when the action definitely won't run.
        var off = false
        /// The skill or subagent that must be used before the action is registered.
        var activation: String? = nil
    }

    /// Shows the scope level for Claude Code and Codex sources. For tools whose configuration comes from files, one
    /// page often lists several configurations with the same name, so each row also identifies the file.
    private static func standing(of item: Item, index: ReportIndex) -> HookStanding {
        switch item.detail {
        case .hook(let hook):
            let personal = hook.context == nil && item.source == .user && item.plugin == nil
            return HookStanding(
                source: personal ? String(localized: "Personal settings") : SourceGroups.sourceName(item, index: index),
                tag: hook.off.map { RowTag(text: $0.sentence, style: .warn) },
                off: hook.off != nil && hook.off?.isUnknown != true, activation: hook.context?.label)
        case .declaration(let fact):
            let place = [fact.scope.label, index.files[item.file]?.path]
            let tag = fact.stateTag.map { tag in
                let text = [tag.text, fact.explanation(index: index)].compactMap(\.self).joined(separator: " · ")
                return RowTag(text: text, style: tag.style)
            }
            return HookStanding(
                source: place.compactMap(\.self).joined(separator: " · "), tag: tag,
                off: fact.state == .disabled || fact.state == .overridden)
        default:
            return HookStanding(source: SourceGroups.sourceName(item, index: index))
        }
    }

    /// Maps the configured type in `handler` to a readable name and system icon. Types come from each tool's Hooks
    /// documentation. Other types appear verbatim.
    private static func handlerLabel(_ handler: String) -> (label: String, symbol: String) {
        switch handler {
        case "command": (String(localized: "Command"), "terminal")
        // ZCode starts the program directly without a shell.
        case "process": (String(localized: "Program"), "terminal")
        case "http": (String(localized: "HTTP request"), "network")
        case "mcp_tool": (String(localized: "MCP tool"), "powerplug")
        case "prompt": (String(localized: "Model prompt"), "text.bubble")
        case "agent": (String(localized: "Subagent"), "person.crop.circle")
        case "module": (String(localized: "Handler file"), "bolt")
        case "": (String(localized: "No type specified"), "bolt")
        default: (handler, "bolt")
        }
    }

    /// What appears first on a hook's command row.
    enum HookLead: Equatable {
        /// The command names a file on this Mac. Shows its filename, such as `pre_tool_use_guard.py`.
        case file(String)
        /// No filename could be resolved for an existing file. Use the first missing file's name.
        case missing(String)
        /// The core didn't identify a file. The command may be written inline or use a path that can only be resolved
        /// in the project. The list uses the existing first line of what the hook runs.
        case command
    }

    /// Checks `.run` and `.argument` references in command order. A command may name both a `.sh` file and a Windows
    /// `.cmd` file. Layerglass doesn't decide which branch runs, so prefer the first found file whose ID `fileName`
    /// resolves. Otherwise use the last path component of the first missing reference. Details list the references
    /// under "Files it names". The core identifies files, so this code doesn't parse the command.
    static func hookLead(_ uses: [Use], fileName: (String) -> String?) -> HookLead {
        let files = uses.filter { ($0.how == .run || $0.how == .argument) }
        for use in files where use.state == .found {
            if let name = use.file.flatMap(fileName) { return .file(name) }
        }
        if let gone = files.first(where: { $0.state == .missing }) {
            // Split the path on `/` and take the last component. A bare filename is already the name we need.
            return .missing(gone.text.split(separator: "/").last.map(String.init) ?? gone.text)
        }
        return .command
    }
}

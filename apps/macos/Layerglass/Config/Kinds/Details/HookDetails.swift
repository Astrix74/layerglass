// Hook details use the same rows across all seven tools to show when the hook fires, what it matches and how it runs.
// The full command and any scripts it references expand on demand.

import SwiftUI

/// A hook handler for Claude Code or Codex.
struct HookDetail: View {
    /// The item, named after the first line of what it runs.
    let item: Item
    /// The hook's contents.
    let hook: Hook
    /// The file that declares the hook.
    let file: FileMeta
    /// The hook's tool. Its catalog supplies the field descriptions.
    let tool: ToolId
    /// Looks up the target name by file ID in the report, using the same local reference as the list.
    @Environment(ConfigurationModel.self) private var model

    /// Shows the declaration and target based on the hook event and handler. Users can open referenced scripts.
    var body: some View {
        if let action = item.hookAction {
            let script = action.script(index: model.index)
            // Fall back to the event name when there's no filename so a long command doesn't crowd the title.
            DetailTitle(name: script ?? hook.event, mono: script != nil, note: hook.description)
            FactsCard {
                if let off = hook.off {
                    OffFact(label: off.label, reason: off.reason)
                }
                if let context = hook.context {
                    FactRow(label: String(localized: "Activation")) {
                        Button(context.label) { model.openItem(context.item, after: true) }
                            .revealedByFocus()
                    }
                }
                HookFacts(action: action, tool: tool)
                PlaceFacts(item: item, file: file)
                UseFacts(label: String(localized: "Files it names"), uses: hook.uses)
                UsedByFacts(ids: [item.id])
                SharedFacts(ids: [item.id])
            }
            HookRuns(action: action).id(item.id)
            FieldListView(fields: hook.fields, owner: .hook, tool: tool)
            HookSource(uses: hook.uses).id(item.id)
        }
    }
}

/// Shows the action's triggering event, match conditions and type on separate rows.
struct HookFacts: View {
    /// The action's contents.
    let action: HookAction
    /// The action's tool. Its catalog explains when the event fires.
    let tool: ToolId

    /// Shows when the event occurs beneath the event name. Shows only the name if the catalog doesn't list the event.
    var body: some View {
        FactRow(label: String(localized: "Trigger event")) {
            Text(verbatim: action.event).font(.body.monospaced())
            if let timing = tool.hookEvents.first(where: { $0.name == action.event })?.sentence?.current {
                Text(verbatim: timing)
                    .font(.callout)
                    .foregroundStyle(.supportingText)
            }
        }
        if let matcher = action.matcher {
            FactRow(label: String(localized: "Configured matcher")) {
                Text(verbatim: matcher).font(.body.monospaced())
            }
        }
        if action.isFolder {
            if !action.runs.isEmpty {
                FactRow(label: String(localized: "Handler file")) { Text(verbatim: action.runs).font(.body.monospaced()) }
            }
        } else if !action.handler.isEmpty {
            FactRow(label: String(localized: "Type")) {
                Text(verbatim: action.handler).font(.body.monospaced())
            }
        }
    }
}

/// Shows only the names of programs and environment variables required by the front matter.
struct HookRequirementFacts: View {
    let requirements: HookRequirements

    var body: some View {
        names(requirements.bins, label: String(localized: "Required programs"))
        names(requirements.anyBins, label: String(localized: "One of these programs"))
        names(requirements.env, label: String(localized: "Required environment variables"))
    }

    /// Omits rows for undeclared requirements.
    @ViewBuilder private func names(_ list: [String], label: String) -> some View {
        if !list.isEmpty {
            FactRow(label: label) {
                Text(verbatim: list.joined(separator: ", ")).font(.body.monospaced())
            }
        }
    }
}

/// When expanded, shows everything the action runs. For a folder hook, the handler file already appears above.
struct HookRuns: View {
    /// The action's contents.
    let action: HookAction

    /// Uses a command label only for actions that are commands.
    private var title: String {
        action.handler == "command" ? String(localized: "Configured command") : String(localized: "Configured action")
    }

    var body: some View {
        if !action.runs.isEmpty, !action.isFolder {
            Card {
                CardRow {
                    DetailDisclosure(
                        title: title,
                        identifier: "hook:action"
                    ) {
                        Text(verbatim: action.runs)
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, Layout.tightSpacing)
                    }
                }
            }
        }
    }
}

/// Reads the source of scripts referenced by the command only when expanded.
struct HookSource: View {
    /// The files the action uses.
    let uses: [Use]

    /// Shows nothing if none of the referenced files are on this Mac.
    var body: some View {
        if uses.contains(where: { ($0.how == .run || $0.how == .argument) && $0.state == .found }) {
            DetailDisclosure(title: String(localized: "Show referenced source"), identifier: "hook:source") {
                RunFileCard(uses: uses)
            }
        }
    }
}

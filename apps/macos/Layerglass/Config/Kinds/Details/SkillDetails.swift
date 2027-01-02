// Shows the full declaration of the selected skill, output style or dynamic workflow. Override relationships come from
// the snapshot. The field card handles file fields and the file view handles directory entries.

import SwiftUI

/// A skill, command or custom Codex prompt.
struct SkillDetail: View {
    /// The selected item.
    let item: Item
    /// The skill's contents.
    let skill: Skill
    /// The skill's file.
    let file: FileMeta
    /// The skill's tool. Its catalog supplies the field descriptions.
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Shows invocation methods, overrides and declared fields. Users can expand directory-based skills and read the
    /// contents of standalone files.
    var body: some View {
        DetailTitle(name: item.name, note: skill.description)
        FactsCard {
            if skill.blockedByPolicy {
                OffFact(
                    label: String(localized: "No effect"),
                    reason: String(localized: "The administrator's strictPluginOnlyCustomization setting blocks this skill's source"))
            }
            // Skills with user-invocable: false don't accept manual commands. If both invocation methods are
            // restricted, state that the skill is unavailable and don't suggest a way to invoke it.
            // https://code.claude.com/docs/en/skills#control-who-invokes-a-skill
            let access = model.index.access(item.id)
            switch access {
            case .manual, .both:
                InvocationFacts(manual: true, command: skill.command, automatic: access == .both, fields: [])
            case .automatic:
                FactRow(label: String(localized: "How to use")) { Text("Claude only") }
            case .neither:
                OffFact(
                    label: String(localized: "No effect"),
                    reason: String(localized: "Its settings keep both you and Claude from using it"))
            case .unavailable:
                if skill.visibility == "off" {
                    OffFact(label: String(localized: "No effect"), reason: String(localized: "Turned off in settings"))
                }
            }
            if let folder = skill.folder {
                FactRow(label: String(localized: "Location")) {
                    PlaceText(path: folder.path, linkTo: folder.linkTo)
                }
                // The location names the whole folder. For a skill supplied by a plugin, also name the plugin.
                PluginFact(item: item)
            } else {
                PlaceFacts(item: item, file: file)
            }
            if let winner = skill.replacedBy, let placed = model.index.items[winner] {
                FactRow(label: String(localized: "Won't run")) {
                    Button {
                        model.openItem(winner, after: true)
                    } label: {
                        Text(verbatim: model.index.files[placed.item.file]?.path ?? placed.item.name)
                    }
                    .actionLink()
                    Text("runs instead")
                        .font(.caption)
                        .foregroundStyle(.supportingText)
                }
            }
            UseFacts(label: String(localized: "Switch"), uses: skill.uses)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
            if let folder = skill.folder {
                FactRow(label: String(localized: "Folder")) {
                    FolderTreeView(folder: folder)
                }
            }
        }
        FieldListView(fields: skill.fields, owner: .skill, tool: tool)
        // Skills defined inside a larger file, such as Codex's built-in skills, have no separate body.
        if item.lines == nil {
            FileTextCard(file: file, bodyOnly: true)
        }
    }
}

/// Shows confirmed manual invocation methods and model invocation permissions. Omits rows without supporting evidence.
struct InvocationFacts: View {
    let manual: Bool?
    let command: String?
    let automatic: Bool?
    let fields: [String]

    var body: some View {
        if let command {
            FactRow(label: String(localized: "How to use")) {
                Text(verbatim: command).font(.body.monospaced()).textSelection(.enabled)
            }
        } else if manual == false {
            FactRow(label: String(localized: "How to use")) { Text("No manual command") }
        }
        if let automatic {
            FactRow(label: String(localized: "Automatic invocation")) {
                Text(verbatim: automatic ? String(localized: "Allowed") : String(localized: "Not allowed"))
            }
        }
        if !fields.isEmpty {
            FactRow(label: String(localized: "Controlled by")) {
                Text(verbatim: fields.joined(separator: ", ")).font(.body.monospaced())
            }
        }
    }
}

/// An output style's current usage status and front matter fields, followed by its instructions.
struct OutputStyleDetail: View {
    /// The output style item.
    let item: Item
    /// The style's contents.
    let style: OutputStyle
    /// The style's file.
    let file: FileMeta
    /// The style's tool. Its catalog supplies the field descriptions.
    let tool: ToolId

    var body: some View {
        DetailTitle(
            name: item.name, tag: style.inUse ? RowTag(text: String(localized: "In use"), style: .on) : nil,
            note: style.description)
        FactsCard {
            PlaceFacts(item: item, file: file)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        FieldListView(fields: style.fields, owner: .outputStyle, tool: tool)
        FileTextCard(file: file, bodyOnly: true)
    }
}

/// A saved dynamic workflow. Shows the command to enter, the stages listed in the script's `meta` and then the script
/// itself. Reads the script as text without running it.
struct WorkflowDetail: View {
    /// The workflow item.
    let item: Item
    /// The workflow's contents.
    let workflow: Workflow
    /// The script file.
    let file: FileMeta

    /// Shows the workflow declaration, description and source of the definition together in one detail view.
    var body: some View {
        DetailTitle(name: item.name, note: workflow.description)
        FactsCard {
            FactRow(label: String(localized: "How to use")) {
                Text(verbatim: workflow.command)
                    .font(.body.monospaced())
            }
            if !workflow.phases.isEmpty {
                FactRow(label: String(localized: "Phases")) {
                    TagRow(tags: workflow.phases.map { RowTag(text: $0) })
                }
            }
            PlaceFacts(item: item, file: file)
        }
        FileTextCard(file: file)
    }
}

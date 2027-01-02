// Details of a declaration for a tool whose configuration comes from files. The window translates the core's
// conclusions and relationships without calculating the tool's precedence rules.
import SwiftUI

/// Shows the description, status and reason, content as written, source, location and relationships to other items.
/// Each relationship links to the other item.
struct DeclarationDetail: View {
    /// The declaration in the current report.
    let item: Item
    /// The conclusion for the current scope.
    let fact: Declaration
    /// The entry file for this snapshot.
    let file: FileMeta
    @Environment(ConfigurationModel.self) private var model

    /// Shows the conclusion first, then the source and relationships. For an item that's a file in its own right, the
    /// contents appear last. For an item inside a configuration file, clicking its location opens the relevant lines.
    var body: some View {
        let hook = item.hookAction
        let script = hook?.script(index: model.index)
        DetailTitle(name: script ?? item.name, mono: fact.folder == nil, tag: fact.stateTag, note: fact.note)
        FactsCard {
            FactRow(label: String(localized: "Status")) {
                Text(verbatim: fact.statusText)
                if let reason {
                    Text(verbatim: reason)
                        .font(.callout)
                        .foregroundStyle(fact.stateTag?.style == .warn ? AnyShapeStyle(.orange) : AnyShapeStyle(.supportingText))
                }
            }
            if let way = fact.invocation {
                InvocationFacts(manual: way.manual, command: way.command, automatic: way.automatic, fields: way.fields)
            }
            if let hook {
                // When the script name is the title, show the hook's own name on a separate line. Don't repeat the name
                // if it's the event.
                if script != nil, item.name != hook.event {
                    FactRow(label: String(localized: "Name")) { Text(verbatim: item.name) }
                }
                HookFacts(action: hook, tool: fact.tool)
                if let requirements = fact.hook?.requirements {
                    HookRequirementFacts(requirements: requirements)
                }
            }
            if let written = fact.written {
                FactRow(label: String(localized: "Value")) { ValueView(value: written) }
            }
            if let server = fact.server {
                ServerFacts(
                    transport: server.transport, command: server.command, url: server.url, env: server.env,
                    headers: server.headers, defaultTransport: server.defaultTransport)
            }
            FactRow(label: String(localized: "From")) {
                // Ordinary settings show only the scope level as their source. Append more specific categories such as
                // "Gateway" or "Commands".
                Text(verbatim: fact.category == .settings ? fact.scope.label : "\(fact.scope.label) · \(fact.category.label)")
            }
            if item.lines != nil {
                // Configuration files in different places often share a name. The line link shows only the filename, so
                // include the full path here.
                FactRow(label: String(localized: "Location")) { PlaceText(path: file.path, linkTo: file.linkTo) }
            }
            PlaceFacts(item: item, file: file)
            ForEach(relations, id: \.kind) { group in
                FactRow(label: group.kind.label) {
                    ForEach(Array(group.others.enumerated()), id: \.offset) { _, other in
                        RelationLink(relation: other)
                    }
                }
            }
            UseFacts(label: String(localized: "Files it names"), uses: fact.uses)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
            if let folder = fact.contents {
                FactRow(label: String(localized: "Folder")) { FolderTreeView(folder: folder) }
            }
        }
        if fact.server != nil, let kind = model.index.items[item.id]?.kind {
            VerificationHelp(kind: kind, tool: fact.tool)
        }
        if let hook { HookRuns(action: hook).id(item.id) }
        if let owner = fact.owner {
            FieldListView(fields: fact.fields, owner: owner, tool: fact.tool)
        }
        if hook == nil { RunFileCard(uses: fact.uses) } else { HookSource(uses: fact.uses).id(item.id) }
        if fact.folder != nil, fact.problem == nil {
            FileTextCard(file: file, bodyOnly: true)
        }
    }

    /// A sentence under the status explains the evidence. Items that take effect as usual omit this line.
    private var reason: String? {
        fact.state == .declared ? fact.reason.label : fact.explanation(index: model.index)
    }

    /// Groups related items by relationship type in the order the core supplies.
    private var relations: [(kind: DeclarationRelationKind, others: [DeclarationRelation])] {
        var groups: [(kind: DeclarationRelationKind, others: [DeclarationRelation])] = []
        for relation in fact.relations {
            if let at = groups.firstIndex(where: { $0.kind == relation.kind }) {
                groups[at].others.append(relation)
            } else {
                groups.append((relation.kind, [relation]))
            }
        }
        return groups
    }
}

/// Shows the file that declares the related item. Clicking opens that item or its file if the item isn't in the current
/// list. For a setting key, appends its value.
private struct RelationLink: View {
    /// The item this relationship points to.
    let relation: DeclarationRelation
    @Environment(ConfigurationModel.self) private var model

    /// Fits the path on one line by truncating the middle and shows the full path on hover. Strikes through overridden
    /// values.
    var body: some View {
        if let file = model.index.files[relation.file] {
            HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                Button(action: open) {
                    Text(verbatim: file.path)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                .actionLink()
                .help(file.path)
                if let value {
                    Text(verbatim: value)
                        .font(.body.monospaced())
                        .strikethrough(relation.kind == .overrides)
                        .foregroundStyle(.supportingText)
                        .lineLimit(1)
                        .layoutPriority(1)
                }
            }
        }
    }

    /// The value written for the related setting key.
    private var value: String? {
        guard let item = relation.item, case .declaration(let fact) = model.index.items[item]?.item.detail else { return nil }
        return fact.setting?.value.summary
    }

    /// Prefers opening the related item.
    private func open() {
        if let item = relation.item, model.index.items[item] != nil {
            model.openItem(item, after: true)
        } else {
            model.openFile(relation.file, after: true)
        }
    }
}

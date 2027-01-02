// A proposed change awaiting a decision. Users can change the scope, switch drafts, and edit text here. Only the
// suggestion changes until acceptance, when files can be edited.
import SwiftUI

/// Shows the proposed edits and the actions to edit or discuss them. A scope control selects where to apply them.
struct CurrentDraft: View {
    let item: Suggestion
    let reach: Reach
    /// Whether the tool is answering or the previous action is still awaiting a result.
    let busy: Bool
    @Binding var edit: DraftEdit?
    @FocusState private var discussing: Bool
    @State private var comparing = false
    @Environment(ImproveModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.cardPadding) {
            VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                ViewThatFits(in: .horizontal) {
                    heading(compact: false)
                    heading(compact: true)
                    VStack(alignment: .leading, spacing: Layout.rowSpacing) {
                        title
                        HStack(spacing: Layout.headerGap) {
                            Spacer(minLength: 0)
                            controls(compact: true)
                        }
                    }
                }
                if let current = edit {
                    DraftEditor(edit: editing(current), saving: busy, discussing: model.place.look.discussion == item.id) {
                        close()
                    } save: {
                        model.save(current, of: item) { close() }
                    }
                } else {
                    FileProposals(files: item.files(for: reach))
                }
            }
            if let before = item.drafts.dropLast().last, edit == nil { comparison(before) }
        }
        .onChange(of: model.place.look.discussion) { before, now in
            // Wait until the card is enabled again after closing a covering column.
            if before == item.id, now == nil, model.place.suggestion == item.id {
                Task { discussing = true }
            }
        }
    }

    /// Uses the last value while the editor disappears because its content has already been cleared. Using
    /// `Binding($edit)` at that point would crash the app.
    private func editing(_ last: DraftEdit) -> Binding<DraftEdit> {
        Binding {
            edit ?? last
        } set: {
            if edit != nil { edit = $0 }
        }
    }

    private func close() { Motion.moving(reduce: reduceMotion) { edit = nil } }

    /// Shows the draft number and author after an edit. Clicking the title lets users switch back to any earlier draft.
    private var title: some View {
        HStack(spacing: Layout.headerGap) {
            SectionLabel(text: "Files to change")
            if let current = item.drafts.last, item.drafts.count > 1 {
                Menu {
                    Picker("Drafts", selection: Binding(get: { current.number }, set: { model.restore($0, of: item) })) {
                        ForEach(item.drafts.reversed(), id: \.number) { draft in
                            Text(verbatim: row(draft)).tag(draft.number)
                        }
                    }
                    .pickerStyle(.inline).labelsHidden()
                } label: {
                    Text(verbatim: draftName(current)).foregroundStyle(.supportingText)
                }
                .menuStyle(.button).buttonStyle(.borderless).font(.callout).fixedSize()
                .disabled(busy || edit != nil)
                .revealedByFocus()
                .accessibilityIdentifier("suggestion:drafts")
            }
        }
    }

    /// Tries a scope menu before moving the actions to a separate line.
    private func heading(compact: Bool) -> some View {
        HStack(spacing: compact ? Layout.rowSpacing : Layout.headerGap) {
            title
            Spacer(minLength: 0)
            controls(compact: compact)
        }
    }

    /// The discussion stays available while a draft is being edited or the tool is answering.
    @ViewBuilder private func controls(compact: Bool) -> some View {
        if edit == nil {
            Button("Edit") {
                Motion.moving(reduce: reduceMotion) { edit = DraftEdit(item, reach: reach) }
            }
            .textAction().font(.callout).disabled(busy)
            .accessibilityIdentifier("suggestion:edit")
        }
        if model.canReview || !item.turns.isEmpty {
            let count = item.conversation.count
            Button {
                model.look { $0.discussion = item.id }
            } label: {
                HStack(spacing: Layout.tightSpacing) {
                    if item.replyFailed {
                        Image(systemName: "exclamationmark.triangle.fill").symbolRenderingMode(.multicolor)
                            .accessibilityLabel("Failed")
                    }
                    if count == 0 { Text("Discuss") } else { Text("Discuss (\(count))") }
                }
            }
            .textAction().font(.callout).fixedSize()
            .focused($discussing)
            .accessibilityIdentifier("suggestion:discuss")
        }
        if edit == nil { ScopeControl(item: item, reach: reach, compact: compact).disabled(busy) }
    }

    /// Shows the previous draft's proposed edits below the current draft for comparison.
    private func comparison(_ draft: SuggestionDraft) -> some View {
        DetailDisclosure(title: row(draft), identifier: "suggestion:previous", expanded: $comparing) {
            FileProposals(files: draft.files)
        }
        .font(.callout).foregroundStyle(.supportingText)
    }

    private func draftName(_ draft: SuggestionDraft) -> String {
        "\(String(localized: "Draft \(draft.number)")) · \(draft.author.label(item.tool))"
    }

    /// The draft number, author, affected scope, and time.
    private func row(_ draft: SuggestionDraft) -> String {
        let place: String =
            switch draft.reach {
            case .global: String(localized: "All projects")
            case .project: draft.project?.title(in: model.inventory.projects) ?? String(localized: "Project")
            }
        let time = Date(milliseconds: draft.created).formatted(.dateTime.month().day().hour().minute())
        return "\(draftName(draft)) · \(place) · \(time)"
    }
}

extension SuggestionDraft {
    /// The changes recommended in this draft.
    var files: [PlannedFile] {
        switch reach {
        case .project: projectFiles
        case .global: globalFiles
        }
    }
}

extension DraftAuthor {
    func label(_ tool: ToolId) -> String {
        switch self {
        case .review: String(localized: "From the review")
        case .tool: String(localized: "Revised by \(tool.name)")
        case .user: String(localized: "Changed by you")
        }
    }
}

/// Selects where to apply the change. Shows options side by side when all proposals are ready. If any option needs the
/// tool to draft a proposal, uses a menu and labels that option to avoid spending quota with a single click.
private struct ScopeControl: View {
    let item: Suggestion
    let reach: Reach
    let compact: Bool
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let choices = item.scopes(in: model.inventory.projects, drafting: model.canReview)
        if choices.count > 1 {
            let picker = Picker("Apply to", selection: selection(choices)) {
                ForEach(choices) { Text(verbatim: label($0)).tag($0.scope) }
            }
            .labelsHidden()
            Group {
                if !compact, choices.count == 2, !choices.contains(where: { $0.source == .tool }) {
                    picker.pickerStyle(.segmented).fixedSize()
                } else {
                    menu(picker)
                }
            }
            .accessibilityIdentifier("suggestion:reach")
            .revealedByFocus()
        }
    }

    /// Sizes the menu to the selected name. The system pop-up picker sizes itself to the longest option.
    private func menu(_ picker: some View) -> some View {
        let name = item.destination(reach, in: model.inventory.projects)
        return Menu {
            picker.pickerStyle(.inline)
        } label: {
            Text(verbatim: name).lineLimit(1).truncationMode(.middle).frame(maxWidth: Layout.nameColumnWidth)
        }
        .menuStyle(.button).fixedSize()
        .accessibilityLabel("Apply to").accessibilityValue(Text(verbatim: name))
    }

    /// Keeps the selection in sync with the scope on display. When the tool drafts a proposal, the selection changes
    /// only once the new draft arrives.
    private func selection(_ choices: [ScopeChoice]) -> Binding<DraftScope> {
        Binding {
            item.scope(for: reach)
        } set: { scope in
            if let choice = choices.first(where: { $0.scope == scope }) { model.choose(choice, for: item, from: reach) }
        }
    }

    private func label(_ choice: ScopeChoice) -> String {
        choice.source == .tool ? String(localized: "\(choice.name) (ask \(item.tool.name) to draft it)") : choice.name
    }
}

/// Lets users edit each proposed change in place or remove files from the draft. Paths verified during review can't be
/// edited.
private struct DraftEditor: View {
    @Binding var edit: DraftEdit
    let saving: Bool
    let discussing: Bool
    let cancel: () -> Void
    let save: () -> Void
    @FocusState private var focused: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            InsetBox {
                ForEach(edit.files.indices, id: \.self) { index in
                    if let last = edit.texts[index] { row(index, text: text(index, last: last)) }
                }
            }
            HStack(spacing: Layout.headerGap) {
                Spacer(minLength: 0)
                Button("Cancel", action: cancel).keyboardShortcut(discussing ? nil : .cancelAction)
                    .accessibilityIdentifier("suggestion:edit:cancel")
                Button("Save", action: save).keyboardShortcut("s", modifiers: .command)
                    .disabled(!edit.canSave).accessibilityIdentifier("suggestion:edit:save")
            }
            .revealedByFocus()
        }
        .disabled(saving)
        .onAppear { focused = edit.texts.firstIndex { $0 != nil } }
    }

    /// Reuses the previous text when a removed file's input field updates one last time.
    private func text(_ index: Int, last: String) -> Binding<String> {
        Binding {
            edit.texts[index] ?? last
        } set: {
            if edit.texts[index] != nil { edit.texts[index] = $0 }
        }
    }

    private func row(_ index: Int, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            HStack(spacing: Layout.rowSpacing) {
                Text(verbatim: edit.files[index].path).font(.callout.monospaced()).foregroundStyle(.supportingText)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
                if edit.canRemove {
                    Button("Remove \(edit.files[index].path)", systemImage: "minus.circle") { edit.texts[index] = nil }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Leave this file out")
                        .accessibilityIdentifier("suggestion:edit:remove:\(index)")
                }
            }
            TextField(edit.files[index].path, text: text, axis: .vertical)
                .labelsHidden().textFieldStyle(.roundedBorder).lineLimit(1...12)
                .focused($focused, equals: index)
                .revealedByFocus()
                .accessibilityIdentifier("suggestion:edit:\(index)")
        }
        .padding(.horizontal, Layout.cardRowPadding)
        .padding(.vertical, Layout.rowSpacing)
    }
}

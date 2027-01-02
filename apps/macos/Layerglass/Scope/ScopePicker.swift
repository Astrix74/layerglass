// The toolbar scope picker lists This Mac and available projects. Modules can add options below "This Mac".
import SwiftUI

/// A tool-independent scope picker that supports searching project paths and distinguishing folders with the same name.
struct ScopePicker<Extra: View>: View {
    /// Whether the popover is open.
    @Binding var choosing: Bool
    /// The current project's name, or `nil` when viewing This Mac.
    let project: String?
    /// The current project's ID. A checkmark identifies it in the list.
    let current: String?
    /// Available projects in the order supplied by the module.
    let projects: [ProjectRow]
    /// Shows a spinner in place of the name while switching scopes.
    var busy = false
    /// Called when the user selects a project or This Mac (`nil`).
    let choose: (ProjectRow?) -> Void
    /// Called after the popover closes and keyboard focus returns to the window.
    var closed: () -> Void = {}
    /// The module's own options. The argument dismisses the popover.
    @ViewBuilder let extra: (_ dismiss: @escaping () -> Void) -> Extra
    @State private var filter = ""

    /// Shows the current scope on a button. Clicking it opens the picker to search for and select a scope.
    var body: some View {
        Button {
            filter = ""
            choosing = true
        } label: {
            if let project {
                Label(project, systemImage: "folder")
            } else {
                Label("This Mac", systemImage: "desktopcomputer")
            }
        }
        .labelStyle(.titleAndIcon)
        .opacity(busy ? 0 : 1)
        .overlay { if busy { ProgressView().controlSize(.small) } }
        .lineLimit(1)
        .truncationMode(.middle)
        .accessibilityIdentifier("scope:choose")
        .popover(isPresented: $choosing) { choices.onDisappear(perform: closed) }
        .onDisappear { choosing = false }
        .disabled(busy)
    }

    /// Matches the search text anywhere in the full path, including the folder name. The path distinguishes folders
    /// with the same name.
    private var matches: [ProjectRow] {
        projects.filter { filter.isEmpty || $0.path.localizedCaseInsensitiveContains(filter) }
    }

    /// The search field, This Mac, the module's own options, and the project list.
    private var choices: some View {
        VStack(alignment: .leading, spacing: 0) {
            TextField("Find a project", text: $filter).textFieldStyle(.roundedBorder).controlSize(.large)
                .autocorrectionDisabled()
                // Pressing Return after typing selects the first match.
                .onSubmit { if !filter.isEmpty, let row = matches.first { pick(row) } }
                .accessibilityIdentifier("scope:filter")
                .padding(.horizontal, Layout.cardRowPadding)
                .padding(.bottom, Layout.rowSpacing)
            ScopeRow(title: String(localized: "This Mac"), symbol: "desktopcomputer", selected: project == nil) { pick(nil) }
                .accessibilityIdentifier("scope:local")
            extra { choosing = false }
            if !projects.isEmpty {
                Divider().padding(.horizontal, Layout.cardRowPadding).padding(.vertical, Layout.tightSpacing)
            }
            if projects.count <= Layout.scopeRowsShown {
                // Use all projects to calculate the height so the popover stays the same size during a search.
                VStack(spacing: 0) { ForEach(projects, id: \.id) { ScopeRow(project: $0, selected: false) {} } }
                    .hidden()
                    .overlay(alignment: .top) { VStack(alignment: .leading, spacing: 0) { found } }
            } else {
                ScrollView { LazyVStack(alignment: .leading, spacing: 0) { found } }
                    .frame(height: Layout.scopeListHeight)
            }
        }
        .padding(.vertical, Layout.cardRowPadding)
        .frame(width: Layout.panelMinWidth)
    }

    /// Projects that match the search.
    @ViewBuilder private var found: some View {
        if matches.isEmpty, !filter.isEmpty {
            Text("No matches").foregroundStyle(.supportingText).padding(Layout.cardRowPadding)
        }
        ForEach(matches, id: \.id) { row in
            ScopeRow(project: row, selected: row.id == current) { pick(row) }
                .help(row.path).accessibilityIdentifier("project:\(row.name)")
        }
    }

    /// Dismisses the popover before switching scopes.
    private func pick(_ row: ProjectRow?) {
        choosing = false
        choose(row)
    }
}

/// A popover row with an icon, name, and path. A checkmark appears on the right for the current selection. The entire
/// row is clickable.
struct ScopeRow: View {
    let title: String
    let symbol: String
    var detail: String?
    var selected = false
    let choose: () -> Void

    var body: some View {
        Button(action: choose) {
            HStack(spacing: Layout.rowSpacing) {
                Image(systemName: symbol)
                    .foregroundStyle(.secondary).frame(width: Layout.sidebarBadgeSize).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: Layout.titleGap) {
                    Text(verbatim: title).lineLimit(1).truncationMode(.middle).help(Text(verbatim: title))
                    if let detail {
                        Text(verbatim: detail).font(.caption).foregroundStyle(.supportingText)
                            .lineLimit(1).truncationMode(.middle)
                    }
                }
                Spacer(minLength: Layout.rowSpacing)
                if selected {
                    Image(systemName: "checkmark")
                        .fontWeight(.semibold).foregroundStyle(Color.accentText).accessibilityHidden(true)
                }
            }
            .padding(.horizontal, Layout.cardRowPadding)
            .padding(.vertical, Layout.rowSpacing)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).clickableRow(selected: selected)

    }
}

extension ScopeRow {
    /// A project with its full path underneath.
    init(project row: ProjectRow, selected: Bool, choose: @escaping () -> Void) {
        self.init(title: row.name, symbol: "folder", detail: row.path, selected: selected, choose: choose)
    }
}

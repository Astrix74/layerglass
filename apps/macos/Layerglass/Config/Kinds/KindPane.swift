// Kind content for tool and project pages. WorkspaceScroll manages padding, scrolling and navigation to search results.

import SwiftUI

/// The middle column of a page. The `Header` shows the tool name and setup on a tool page or the project on a project
/// page.
struct KindPane<Header: View>: View {
    /// The tool whose configuration is on display.
    let tool: ToolId
    /// The setup on display.
    let setup: Setup
    /// The kinds listed on this page.
    let kinds: [Kind]
    /// The selected tab.
    let tab: KindTab
    /// Project data and folder on a project page, or `nil` on a tool page.
    var project: (data: ProjectData, path: String)? = nil
    @ViewBuilder let header: () -> Header
    @Environment(ConfigurationModel.self) private var model
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            // Under This Mac, only Overview has a header. Project notices need to appear on every page, so the project
            // page chooses its own header content.
            if tab == .summary || project != nil { header() }
            if let kind {
                KindHeaderView(kind: kind.id, tool: tool, directory: model.tool(tool).map { ($0, setup) })
                let settings = merged(kind)
                let sections = settings == nil ? sections(of: kind) : []
                let diagnostics = standaloneDiagnostics(for: kind, settings: settings, sections: sections)
                if !diagnostics.isEmpty {
                    Card {
                        CardRow {
                            DiagnosticNotes(diagnostics: diagnostics, category: kind.id)
                        }
                    }
                }
                if let settings {
                    // Merge settings on the project page according to the official rules.
                    MergedSettingsView(kind: kind, settings: settings, tool: tool, setup: setup)
                } else {
                    if sections.isEmpty, diagnostics.isEmpty {
                        Card {
                            CardRow {
                                EmptyKindView(
                                    name: tool.name(for: kind.id),
                                    hint: KindSections.empty(for: kind.id, tool: tool, setup: setup, project: project?.path))
                            }
                        }
                    }
                    KindSectionList(sections: sections)
                }
            } else if tab == .allFiles {
                AllFilesView(
                    tool: tool, folders: project?.data.folders ?? model.baseIndex.sources[tool]?.folders ?? [],
                    diagnostics: project?.data.diagnostics ?? model.currentSidebar?.diagnostics[tool] ?? DiagnosticIndex())
            } else {
                ScopeOverview(tool: tool, tab: tab)
            }
        }
    }

    /// Diagnostics for the top of the page. Omits those already shown in file cards or their rows. Keeps issues caused
    /// by other kinds so users can follow the notice back to the source file.
    private func standaloneDiagnostics(
        for kind: Kind, settings: ProjectSettings?, sections: [ListSection]
    ) -> [ConfigurationDiagnostic] {
        let cards =
            settings.map { value in
                Set(value.apart + value.unresolved + value.layered.map(\.file))
            } ?? Set(sections.compactMap(\.card?.file))
        return model.diagnostics(for: tool).categories[kind.id, default: []]
            .filter { $0.kind != kind.id || !cards.contains($0.source.file) }
    }

    /// Returns the project's merged settings for Settings or Codex configuration. Keep the section even without files
    /// or items if there are unresolved or excluded entries. Otherwise an empty kind can show where to put files.
    private func merged(_ kind: Kind) -> ProjectSettings? {
        guard let project, kind.id == .settings || kind.id == .codexConfig, let settings = project.data.settings
        else { return nil }
        let nothing =
            kind.files.isEmpty && kind.items.isEmpty && settings.unresolved.isEmpty && settings.notCounted.isEmpty
        return nothing ? nil : settings
    }

    /// Builds sections for one kind. Project pages list instructions in the order they're read and handle other kinds
    /// just like tool pages.
    private func sections(of kind: Kind) -> [ListSection] {
        let sections: [ListSection]
        if !kind.isDeclared, kind.id == .claudeMd || kind.id == .codexInstructions {
            guard let order = model.index.facts[tool]?.order else { return [] }
            sections = KindSections.readOrder(kind, order: order)
        } else {
            sections = KindSections.sections(for: kind, tool: tool, setup: setup, index: model.index)
        }
        return KindSections.markingLinks(sections, index: model.index)
    }

    /// The selected kind, or `nil` when "Source files" is selected.
    private var kind: Kind? {
        guard case .kind(let id) = tab else { return nil }
        return kinds.first { $0.id == id }
    }
}

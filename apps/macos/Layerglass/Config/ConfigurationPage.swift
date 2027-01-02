// Pages in the main area of Configuration show loading progress, failure details, Overview, kinds, source files and
// projects.
import SwiftUI

/// The current page has its own observation lifetime. It releases the old environment objects when the module stops.
struct ConfigurationPage: View {
    /// Shows nothing once the module stops.
    let module: ConfigurationModule
    /// The current width of the main area.
    let width: CGFloat

    /// Reserves space for the list and details before the report is ready and disables interaction until then.
    var body: some View {
        ZStack {
            if let model = module.model {
                ConfigurationArea(room: width) { ConfigurationContent() }
                    .environment(model.phase == .ready ? model : nil)
                    .moduleVisible(model.phase == .ready)
                content(model)
                    .overlay(alignment: .bottom) { ChangeNotice(changes: model.changes) }
                    .environment(model)
                    .task { await ToolIcons.shared.load() }
            }
        }
    }

    /// Allows access to the configuration report only after the current scan has finished publishing it.
    @ViewBuilder private func content(_ model: ConfigurationModel) -> some View {
        switch model.phase {
        // Fill the page while loading and when reading fails.
        case .loading:
            LoadingView()
        case .failed(let reason):
            ContentUnavailableView {
                Label("Couldn’t read the configuration", systemImage: "exclamationmark.triangle")
            } description: {
                Text(verbatim: reason)
            } actions: {
                Button("Retry") { module.restart() }.accessibilityIdentifier("configuration:retry")
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .ready:
            Color.clear.allowsHitTesting(false)
        }
    }
}

/// The main content area of a ready window. Scope, tool and kind changes all take place in the same column.
struct ConfigurationContent: View {
    /// Navigation and the read-only report for this window.
    @Environment(ConfigurationModel.self) private var model: ConfigurationModel?

    var body: some View {
        WorkspaceScroll {
            if let model {
                page(model).environment(model).id(ObjectIdentifier(model))
            }
        }
        .pageArrival(when: model?.navigation.location.visitID)
    }

    /// Releases content and row state when the user leaves Configuration. Only the empty scroll viewport remains.
    @ViewBuilder private func page(_ model: ConfigurationModel) -> some View {
        if case .project(let id) = model.navigation.current {
            ProjectPageView(projectID: id)
        } else if let tool = model.currentTool {
            let home = model.navigation.current == .overview
            let files =
                !home && model.navigation.location.tab == .allFiles
                && model.tool(tool).flatMap(model.pageSetup(of:)) != nil
            LocalPages(tool: tool, home: home, files: files)
        } else {
            NoToolsView()
        }
    }
}

/// Under This Mac, Overview and the most recently opened source tree share a scroll view. Opening a project removes the
/// entire This Mac branch. This view retains no detail, project or individual kind views.
private struct LocalPages: View {
    /// The selected tool determines both Overview and the kinds.
    let tool: ToolId
    /// Whether Overview is currently visible.
    let home: Bool
    /// Whether the user has selected Source files and the current tool has a setup to browse.
    let files: Bool
    /// Remembers just one tool ID. After a scope change or external refresh, the tree and diagnostics still come from
    /// the same up-to-date index.
    @State private var lastFilesTool: ToolId?
    /// Overview, Source files and kinds under This Mac share the window's snapshot.
    @Environment(ConfigurationModel.self) private var model

    /// Preserves the expansion state of a previously visited Source files page. Hides stale directories when no valid
    /// setup remains.
    var body: some View {
        let source = files ? tool : lastFilesTool
        ZStack(alignment: .topLeading) {
            OverviewView(id: tool).localPage(visible: home)
            if let source, let sidebar = model.currentSidebar, let list = sidebar.index.sources[source],
                let setup = sidebar.index.selected[source], model.tool(source)?.status.available == true
            {
                VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                    AllFilesView(
                        tool: source, folders: list.folders,
                        diagnostics: sidebar.diagnostics[source] ?? DiagnosticIndex(), visible: files)
                }
                .id(setup)
                .localPage(visible: files)
            }
            if !home && !files { ToolPageView(toolID: tool) }
        }
        .onChange(of: files ? tool : nil, initial: true) { _, opened in
            if let opened { lastFilesTool = opened }
        }
    }
}

private extension View {
    /// Excludes hidden containers from mouse, keyboard and VoiceOver events. The caller clears their data.
    func moduleVisible(_ visible: Bool) -> some View {
        opacity(visible ? 1 : 0)
            .disabled(!visible)
            .allowsHitTesting(visible)
            .accessibilityHidden(true, isEnabled: !visible)
    }

    /// Collapsed content takes up no scroll height and stays out of keyboard, pointer and accessibility navigation.
    func localPage(visible: Bool) -> some View {
        // Keep background pages at reading width so toggling details on the current page doesn't repeatedly reflow
        // their text. The outer frame takes up no width or height.
        frame(width: visible ? nil : Layout.pageWidth, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .opacity(visible ? 1 : 0)
            .frame(width: visible ? nil : 0, height: visible ? nil : 0, alignment: .topLeading)
            .disabled(!visible)
            .allowsHitTesting(visible)
            .accessibilityHidden(true, isEnabled: !visible)
    }
}

/// Centers the progress ring in the current column's available space. VoiceOver reads the progress description without
/// the text shifting the ring's center.
struct LoadingView: View {
    var body: some View {
        ProgressView()
            .controlSize(.regular)
            .accessibilityLabel("Reading the configuration…")
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
    }
}

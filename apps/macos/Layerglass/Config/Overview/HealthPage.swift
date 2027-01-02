// Health shows one row per issue with the problem, its impact, and the affected file. Clicking the row opens the
// affected lines in the detail column with instructions for resolving the issue.
import SwiftUI

/// All check results for the current tool and scope. The count reflects the root causes the core reports.
struct HealthPage: View {
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        let issues = model.diagnostics(for: tool).all
        PageHeading(title: String(localized: "Health"), symbol: KindTab.health.symbol) { EmptyView() }
        Card {
            let incomplete = model.incompleteKinds(for: tool)
            if issues.isEmpty && incomplete.isEmpty {
                CardRow {
                    Label {
                        Text("No issues found in checked sources")
                    } icon: {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                    }
                }
            }
            ForEach(issues, id: \.id) { HealthRow(issue: $0, tool: tool) }
            UncheckedKinds(kinds: incomplete, tool: tool)
        }
    }
}

/// Lists each partially checked kind on its own row. Clicking a row shows what Layerglass could read. Other issues may
/// have gone undetected.
struct UncheckedKinds: View {
    let kinds: [Kind]
    let tool: ToolId
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        ForEach(kinds, id: \.id) { kind in
            Button {
                model.choose(.kind(kind.id), of: tool)
            } label: {
                CardRow {
                    HStack(spacing: Layout.rowSpacing) {
                        Image(systemName: DiagnosticState.unknown.symbol).foregroundStyle(DiagnosticState.unknown.tint)
                            .frame(width: Layout.sidebarBadgeSize).accessibilityHidden(true)
                        Text("\(tool.name(for: kind.id)) couldn’t be checked completely")
                        Spacer(minLength: Layout.rowSpacing)
                        ForwardArrow()
                    }
                }.contentShape(Rectangle())
            }
            .buttonStyle(.plain).clickableRow()
            .accessibilityIdentifier("health:unchecked:\(kind.id)")
        }
    }
}

/// An issue row shared by Health and Overview. Other locations involved in a conflict appear below as separate links.
struct HealthRow: View {
    let issue: ConfigurationDiagnostic
    let tool: ToolId
    var identifier = "diagnostic:source"
    @Environment(ConfigurationModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button {
                open(issue.source)
            } label: {
                CardRow { summary }.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .clickableRow(selected: isOpen(issue.source))
            .accessibilityIdentifier(identifier)
            ForEach(Array(issue.related.enumerated()), id: \.offset) { _, source in
                if let file = model.index.files[source.file] {
                    Button("Open related source: \(file.path)") { open(source) }
                        .actionLink()
                        .font(.callout)
                        .padding(.leading, Layout.cardPadding + Layout.sidebarBadgeSize + Layout.rowSpacing)
                        .padding(.bottom, Layout.cardRowPadding)
                }
            }
        }
    }

    /// Gives the icon its own column so the lines to its right align.
    private var summary: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Image(systemName: issue.state.symbol).foregroundStyle(issue.state.tint)
                .frame(width: Layout.sidebarBadgeSize).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(verbatim: issue.summary).fontWeight(.medium)
                Group {
                    Text(verbatim: issue.impact)
                    if !issue.affected.isEmpty {
                        Text("Also affects \(issue.affected.map(tool.name(for:)).formatted(.list(type: .and)))")
                    }
                    if let file = model.index.files[issue.source.file] {
                        Text(verbatim: place(file)).lineLimit(2).truncationMode(.middle)
                    }
                }
                .font(.callout).foregroundStyle(.supportingText)
            }
            Spacer(minLength: Layout.rowSpacing)
            TagView(tag: RowTag(text: tool.name(for: issue.kind)))
            ForwardArrow()
        }
    }

    /// Names the affected item and its file, followed by the line number in the file on disk when known.
    private func place(_ file: FileMeta) -> String {
        var parts = [issue.source.item.flatMap { model.index.items[$0]?.item.name }, file.path].compactMap(\.self)
        if let lines = issue.source.lines, !file.origin.hasDecodedLines {
            parts.append(String(localized: "Line \(Int(lines.from))"))
        }
        return parts.joined(separator: " · ")
    }

    /// Opens the affected file in the detail column at the lines with the problem.
    private func open(_ source: DiagnosticSource) {
        model.openFile(source.file, lines: source.lines.map { $0.from...$0.to })
    }

    /// Distinguishes multiple issues in the same file by the lines currently open.
    private func isOpen(_ source: DiagnosticSource) -> Bool {
        guard case .file(let file, let lines, _) = model.panel.current else { return false }
        return file == source.file && lines == source.lines.map { $0.from...$0.to }
    }
}

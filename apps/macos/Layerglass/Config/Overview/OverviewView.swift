// Overview for This Mac follows the selected tool and lists configuration locations and how Layerglass found them. The
// account appears directly below the configuration. The summary counts only the selected setup.

import SwiftUI

/// The Overview page.
struct OverviewView: View {
    /// The title and Health summary must refer to the same tool.
    let id: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Updates the menu and Health summary together when the user selects another setup.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            if let tool = model.tool(id) {
                ToolCard(tool: tool)
                if model.currentSidebar?.installations.first(where: { $0.name == id.name })?.restricted == true {
                    Label("Some configuration locations could not be checked.", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.supportingText)
                }
                if tool.status.available {
                    if let sidebar = model.currentSidebar {
                        ScopeSummary(
                            tool: id, diagnostics: sidebar.diagnostics[id] ?? DiagnosticIndex(),
                            kinds: model.pageSetup(of: tool)?.kinds ?? [], sources: sidebar.sources)
                    } else {
                        LoadingView()
                    }
                }
            }
        }
    }
}

/// A tool card in Overview. For an installed tool, clicking the top row opens the tool page. Clicking a setup row also
/// selects that setup. For a missing tool, clicking anywhere on the card opens its page showing the locations checked.
struct ToolCard: View {
    /// The tool this card represents.
    let tool: Tool
    @Environment(ConfigurationModel.self) private var model

    /// Shows a configuration summary or the locations checked, depending on the discovery status.
    var body: some View {
        if tool.status.available {
            Card {
                Button {
                    model.visit(.tool(tool.id))
                } label: {
                    CardRow {
                        ToolTitle(tool: tool)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .clickableRow()
                .accessibilityIdentifier("overview:\(tool.id)")
                ForEach(tool.setups, id: \.id) { setup in
                    Button {
                        open(setup)
                    } label: {
                        CardRow {
                            HStack(spacing: Layout.rowSpacing) {
                                if tool.setups.count > 1, model.shownSetup(of: tool)?.id == setup.id {
                                    Image(systemName: "checkmark").foregroundStyle(Color.accentText).accessibilityHidden(true)
                                }
                                SetupSummary(setup: setup, status: tool.status)
                                    .frame(minHeight: Layout.overviewRowHeight)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .clickableRow()
                    .accessibilityAddTraits(model.shownSetup(of: tool)?.id == setup.id ? .isSelected : [])
                    .accessibilityIdentifier("overview:\(tool.id):\(setup.home)")
                    CardRow { AccountRow(tool: tool.id, setup: setup) }
                }
            }
        } else {
            Button {
                model.visit(.tool(tool.id))
            } label: {
                Card {
                    CardRow {
                        ToolTitle(tool: tool)
                    }
                    ForEach(tool.id.placesLookedIn, id: \.self) { place in
                        CardRow {
                            CheckedPlaceText(place: place, absent: tool.status == .notFound)
                        }
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .revealedByFocus()
            .accessibilityIdentifier("overview:\(tool.id)")
        }
    }

    /// Opens the tool page and selects `setup`.
    private func open(_ setup: Setup) {
        model.visit(.tool(tool.id))
        model.show(setup.id, of: tool.id)
    }
}

/// Shows the tool logo and name, followed by the selected client's summary, the tool version or its status, in that
/// order of preference. Available tools also show a navigation arrow.
struct ToolTitle: View {
    @Environment(ConfigurationModel.self) private var model
    /// The heading shared by initial discovery results and the full report.
    let heading: ToolHeading
    /// Extracts the tool, version, and status from the full snapshot to match the startup heading.
    init(tool: Tool) {
        heading = ToolHeading(id: tool.id, version: tool.version, status: tool.status)
    }
    /// Builds the startup heading directly from the newly discovered tool information.
    init(heading: ToolHeading) { self.heading = heading }

    /// Draws the heading from the tool ID, version, and status available at startup.
    var body: some View {
        HStack(alignment: .center, spacing: Layout.headerGap) {
            ToolBadge(tool: heading.id, size: Layout.pageIconSize, installed: heading.status.available)
            VStack(alignment: .leading, spacing: Layout.titleGap) {
                Text(verbatim: heading.id.name)
                    .font(.title3.weight(.semibold))
                if let subtitle = model.client(for: heading.id)?.summary ?? heading.version ?? heading.status.label {
                    Text(verbatim: subtitle)
                        .foregroundStyle(.supportingText)
                        .monospacedDigit()
                }
            }
            Spacer()
            if heading.status.available {
                ForwardArrow()
            }
        }
    }
}

/// A setup row shows the folder location and how Layerglass found it. The right side identifies who handles requests.
struct SetupSummary: View {
    /// The setup this row represents.
    let setup: Setup
    /// The discovery status determines whether to show a directory or a standalone record file.
    let status: ToolStatus

    /// Fits the configuration location and provider information into the available width.
    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
                location.fixedSize(horizontal: true, vertical: false)
                Spacer(minLength: Layout.rowSpacing)
                ProviderLabel(setup: setup)
            }
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                location
                ProviderLabel(setup: setup)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// Shows the location and discovery method in one column. On narrow cards, moves the provider to the next line to
    /// leave room for the name.
    private var location: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Text(verbatim: status.location(of: setup))
            Text(verbatim: setup.how.label)
                .font(.callout)
                .foregroundStyle(.supportingText)
        }
    }
}

/// Shows "Not found" on a missing tool's page and lists each location checked on a separate line.
struct NotFoundView: View {
    /// The tool this page describes.
    let tool: Tool

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            if let status = tool.status.label {
                Text(verbatim: status).font(.headline)
            }
            if tool.status == .unreadable {
                Text("Layerglass couldn’t open one of these places. Check its permissions in Finder.")
                    .foregroundStyle(.supportingText)
            }
            ForEach(tool.id.placesLookedIn, id: \.self) { place in
                CheckedPlaceText(place: place, absent: tool.status == .notFound)
            }
        }
    }
}

/// A full page shown when no tools are found. It lists the tools and configuration folders checked and explains how to
/// add configurations stored elsewhere.
struct NoToolsView: View {
    /// States the result in the heading, lists the tools individually in the card, and offers a way to add a folder in
    /// the last row.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            VStack(alignment: .leading, spacing: Layout.titleGap) {
                Text("No tools detected").font(.largeTitle.weight(.semibold))
                Text("Layerglass looked for the settings folders, commands, apps, Homebrew and npm packages of these tools.")
                    .foregroundStyle(.supportingText)
            }
            Card {
                ForEach(ToolId.supported, id: \.self) { tool in
                    CardRow {
                        HStack(spacing: Layout.rowSpacing) {
                            ToolBadge(tool: tool, installed: false)
                            Text(verbatim: tool.name)
                            Spacer(minLength: Layout.rowSpacing)
                            Text(verbatim: tool.placesLookedIn.first ?? "").foregroundStyle(.supportingText)
                        }
                    }
                }
                CardRow { AddSetupRow() }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("tools:none")
    }
}

/// Lists locations checked. Reports a missing configuration only when its absence is confirmed.
private struct CheckedPlaceText: View {
    /// The path or installation method checked.
    let place: String
    /// Whether the local search establishes that the configuration is absent.
    let absent: Bool

    /// Uses the check results to distinguish missing paths from locations found.
    var body: some View {
        Text(verbatim: absent ? String(localized: "No \(place)") : place)
            .foregroundStyle(.supportingText)
    }
}

extension ToolClient {
    /// Never substitutes another client's version for the current client's missing version.
    var summary: String {
        var fields = [channel, version ?? String(localized: "Unknown version")]
        if let cliVersion { fields.append("CLI \(cliVersion)") }
        if desktop && channel != "macOS" { fields.append(String(localized: "Desktop app")) }
        if linkedCommand { fields.append(String(localized: "Linked command")) }
        return fields.joined(separator: " · ")
    }
}

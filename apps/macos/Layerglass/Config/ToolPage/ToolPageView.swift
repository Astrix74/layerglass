// Shows the selected local configuration or where Layerglass looked if it couldn't find the tool. The kind header holds
// the folder menu. Account records stay in Overview.

import SwiftUI

/// The tool page.
struct ToolPageView: View {
    /// The tool to show.
    let toolID: ToolId
    @Environment(ConfigurationModel.self) private var model

    /// Chooses the title, kinds, and empty state based on the current tool and selected configuration.
    var body: some View {
        Group {
            if let tool = model.tool(toolID) {
                if model.isLoadingSetup(for: tool) {
                    LoadingView()
                } else if let setup = model.pageSetup(of: tool) {
                    KindPane(
                        tool: toolID, setup: setup, kinds: setup.kinds,
                        tab: model.navigation.location.selection(in: setup.kinds)
                    ) {
                        ToolHeaderView(tool: tool, setup: setup)
                    }
                } else {
                    VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                        ToolHeaderView(tool: tool, setup: nil)
                        Card {
                            CardRow {
                                NotFoundView(tool: tool)
                            }
                            // The configuration may be somewhere Layerglass can't find it, such as a separate copy
                            // another app keeps for the tool.
                            CardRow {
                                AddSetupRow()
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The tool page header: a large logo and the name, with the version, the location of the setup and how it was found
/// below. The location is a menu (`SetupMenu`) for switching between setups or adding a configuration from another
/// folder.
struct ToolHeaderView: View {
    @Environment(ConfigurationModel.self) private var model
    /// The tool shown here.
    let tool: Tool
    /// The setup on display, or `nil` if the tool isn't installed.
    let setup: Setup?

    /// Combines the version and the location of the configuration into the page title.
    var body: some View {
        HStack(alignment: .center, spacing: Layout.headerGap) {
            ToolBadge(tool: tool.id, size: Layout.pageIconSize, installed: tool.status.available)
            VStack(alignment: .leading, spacing: Layout.titleGap) {
                Text(verbatim: tool.id.name)
                    .font(.largeTitle.weight(.semibold))
                    .foregroundStyle(.primary)
                if let setup {
                    // The setup location opens a menu for switching setups. Even with just one setup, users can add a
                    // configuration from elsewhere.
                    HStack(spacing: 0) {
                        if let status = model.client(for: tool.id)?.summary ?? tool.version ?? tool.status.label {
                            Text(verbatim: "\(status) · ")
                        }
                        SetupMenu(tool: tool, setup: setup)
                    }
                    .font(.callout)
                    .foregroundStyle(.supportingText)
                }
            }
            Spacer()
        }
    }
}

/// Shows only separately configured providers and errors outside the account row.
struct ProviderLabel: View {
    /// The setup whose local provider details appear here.
    let setup: Setup

    var body: some View {
        if let provider = setup.provider {
            if case .saved(let method, _, _) = setup.login, method == provider {
                EmptyView()
            } else {
                ProviderBadge(provider: provider)
            }
        } else if let issue = setup.providerIssue, issue != .noRecord || setup.login != .missing {
            Text(verbatim: issue.label)
                .font(.callout)
                .foregroundStyle(.supportingText)
        }
    }
}

/// The provider's icon and name.
struct ProviderBadge: View {
    let provider: Provider

    var body: some View {
        Label {
            Text(verbatim: provider.label)
        } icon: {
            Image(systemName: provider.symbol)
        }
        .font(.callout)
        .padding(.horizontal, Layout.rowSpacing)
        .padding(.vertical, Layout.tightSpacing)
        .background(.quaternary, in: Capsule())
    }
}

extension Provider {
    /// The icon before the provider name: a person for an account, a key for an API key and a server for everything
    /// else.
    var symbol: String {
        switch self {
        case .accountRecord: "person.crop.circle"
        case .apiKey: "key"
        case .endpoint, .cloud: "server.rack"
        }
    }
}

// ItemDetailView routes MCP servers, hooks and subagents to their respective detail views. These views use the snapshot
// to show connections, declaration locations, script references and reasons why items are disabled. Selecting a source
// opens the registered file in the detail column.

import SwiftUI

/// Details for one MCP server.
struct McpServerDetail: View {
    /// The item, named after the server.
    let item: Item
    /// The server's content.
    let server: McpServer
    /// The file that declares the server.
    let file: FileMeta
    /// The kind the server belongs to.
    let kind: KindId
    /// The tool the server belongs to. Field descriptions come from this tool's catalog.
    let tool: ToolId

    /// Shows the MCP declaration, source and referenced files by transport.
    var body: some View {
        DetailTitle(name: item.name)
        FactsCard {
            if let off = server.off {
                OffFact(label: off.label, reason: off.reason)
            }
            ServerFacts(
                transport: server.transport, command: server.command, url: server.url, env: server.env,
                headers: server.headers)
            InheritedTransportFacts(server: server)
            PlaceFacts(item: item, file: file)
            UseFacts(label: String(localized: "Files it names"), uses: server.uses)
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        VerificationHelp(kind: kind, tool: tool)
        FieldListView(fields: server.fields, owner: .mcpServer, tool: tool)
        RunFileCard(uses: server.uses)
    }
}

/// If the merged server gets its address, program or arguments from other files, links each one to the declaration that
/// supplies it.
private struct InheritedTransportFacts: View {
    /// The merged server.
    let server: McpServer

    var body: some View {
        let (transport, arguments) = (server.inheritedTransport, server.inheritedArguments)
        if let transport, transport == arguments {
            InheritedTransportFact(label: String(localized: "Command from"), transport: transport)
        } else {
            if let transport {
                InheritedTransportFact(
                    label: server.command == nil && server.url != nil
                        ? String(localized: "Address from") : String(localized: "Program from"),
                    transport: transport)
            }
            if let arguments {
                InheritedTransportFact(label: String(localized: "Arguments from"), transport: arguments)
            }
        }
    }
}

/// Identifies the declaration that supplies one part of the connection.
private struct InheritedTransportFact: View {
    /// Which part of the connection this is.
    let label: String
    /// The declaration that supplies it.
    let transport: McpTransportSource
    @Environment(ConfigurationModel.self) private var model

    /// Shows the declaration's lines if it's on this page. Otherwise, opens its file.
    var body: some View {
        if let file = model.index.files[transport.file] {
            FactRow(label: label) {
                HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
                    TagView(tag: transport.source.tag)
                    if let lines = model.index.items[transport.item]?.item.lines {
                        WrittenLink(file: file, lines: lines)
                    } else {
                        Button {
                            model.openFile(file.id, after: true)
                        } label: {
                            Text(verbatim: file.path)
                        }
                        .actionLink()
                    }
                }
            }
        }
    }
}

/// Shows how to connect to an MCP server, with one row per detail and no rows for omitted values. All tools share this
/// view.
struct ServerFacts: View {
    /// The transport specified in the file or used by default by the tool.
    let transport: String?
    /// The program to launch and its arguments on one line.
    let command: String?
    /// The remote server's address.
    let url: String?
    /// Environment variables passed to the server.
    let env: Value?
    /// Request headers sent when connecting.
    let headers: Value?
    var defaultTransport = false

    /// Shows connection details first, followed by environment variables and request headers. Users can select and copy
    /// the command and address.
    var body: some View {
        if let transport, !transport.isEmpty {
            written(transport, label: defaultTransport ? String(localized: "Default transport") : String(localized: "Connects by"))
        }
        if let command {
            written(command, label: String(localized: "Command"))
        }
        if let url {
            written(url, label: String(localized: "Address"))
        }
        if let env {
            FactRow(label: String(localized: "Variables")) { ValueView(value: env) }
        }
        if let headers {
            FactRow(label: String(localized: "Headers")) { ValueView(value: headers) }
        }
    }

    /// Text exactly as written in the file.
    private func written(_ text: String, label: String) -> some View {
        FactRow(label: label) {
            Text(verbatim: text)
                .font(.body.monospaced())
                .textSelection(.enabled)
        }
    }
}

/// When expanded, shows how to verify this kind of configuration in the original tool. Every server detail view
/// includes this help because a configuration file can't establish whether the server is online.
struct VerificationHelp: View {
    /// The item's kind.
    let kind: KindId
    /// The item's tool. Its catalog supplies the verification instructions.
    let tool: ToolId

    /// Lets users select and copy instructions that contain commands. Shows nothing for kinds with no verification
    /// method in the official documentation.
    var body: some View {
        if let verify = tool.info(for: kind)?.verify {
            // Give the heading and arrow one system button and one VoiceOver focus target. Keep the body text
            // independently selectable.
            DetailDisclosure(title: String(localized: "Verify in the original tool"), identifier: "detail:verification") {
                VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                    Text(verbatim: verify.text.current)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("detail:guidance")
                    DocsLink(url: verify.link.current) {
                        Label("Official docs", systemImage: "arrow.up.right.square")
                    }
                }
                .transition(.identity)
            }
            // Disable layout animations only inside the instructions so the detail column can still animate when it
            // fills the window or returns to its original size.
            .transaction {
                $0.animation = nil
                $0.disablesAnimations = true
            }
        }
    }
}

/// Explains why a subagent doesn't load when applicable and how to invoke a plugin's subagent. Lists preloaded skills
/// and memory, then fields and finally the subagent's instructions.
struct SubagentDetail: View {
    /// The subagent item.
    let item: Item
    /// The subagent's contents.
    let agent: Subagent
    /// The subagent's file.
    let file: FileMeta
    /// The subagent's tool. Its catalog supplies the field descriptions.
    let tool: ToolId

    /// Uses subagent metadata to show the scope, declaration source and full definition.
    var body: some View {
        DetailTitle(name: item.name, note: agent.description)
        FactsCard {
            if let skip = agent.skip {
                OffFact(label: String(localized: "Written, but not loaded"), reason: skip.reason)
            }
            if let scoped = agent.scopedName {
                FactRow(label: String(localized: "Called")) {
                    Text(verbatim: scoped)
                        .font(.body.monospaced())
                }
            }
            PlaceFacts(item: item, file: file)
            UseFacts(label: String(localized: "Preloads"), uses: agent.uses.filter { $0.how == .preload })
            UseFacts(label: String(localized: "Memory"), uses: agent.uses.filter { $0.how == .memory })
            UsedByFacts(ids: [item.id])
            SharedFacts(ids: [item.id])
        }
        FieldListView(fields: agent.fields, owner: .subagent, tool: tool)
        FileTextCard(file: file, bodyOnly: true)
    }
}

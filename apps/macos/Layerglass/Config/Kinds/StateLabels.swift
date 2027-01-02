// Turns component states from the core into localizable text. The kind list and detail view share the same
// explanations.

import Foundation

extension Source {
    /// The source name, such as "Personal" or "Plugin". It labels groups in kinds organized by source and source tags
    /// on project page rows.
    var label: String {
        switch self {
        case .managed: String(localized: "Administrator")
        case .user: String(localized: "Personal")
        case .plugin: String(localized: "Plugin")
        case .synced: String(localized: "Synced from claude.ai")
        case .project: String(localized: "Project")
        case .local: String(localized: "Local")
        case .autoMemory: String(localized: "Auto memory")
        }
    }

    /// A tag with the source name and a distinct color for each source.
    var tag: RowTag { RowTag(text: label, style: .source(self)) }
}

extension Item {
    /// The source tag for a project page row. For tools whose configuration is read file by file, the tag shows a more
    /// specific scope, such as system configuration or a parent directory of the project.
    var sourceTag: RowTag {
        if case .declaration(let fact) = detail { RowTag(text: fact.scope.label, style: .source(source)) } else { source.tag }
    }
}

extension PluginState {
    /// The label on the right of the plugin row shows whether the plugin is installed and enabled.
    var label: String {
        switch self {
        case .on: String(localized: "On")
        case .off: String(localized: "Off")
        case .missing: String(localized: "Not installed")
        case .conflict: String(localized: "Plugin conflict")
        case .invalid: String(localized: "Invalid manifest")
        case .incompatible: String(localized: "Version mismatch")
        case .restricted: String(localized: "Restricted by policy")
        case .untrusted: String(localized: "Project not trusted")
        case .shadowed: String(localized: "Overridden by another plugin")
        case .contextUnknown, .installationUnknown: String(localized: "Status unknown")
        case .noSwitch: String(localized: "No switch written")
        }
    }

    /// Uses the "On" style for enabled plugins, a warning for missing or unloaded plugins, and the plain style for
    /// disabled plugins or those without an explicit switch.
    var tagStyle: RowTag.Style {
        switch self {
        case .on: .on
        case .missing, .invalid, .incompatible, .conflict, .restricted, .untrusted, .contextUnknown, .shadowed: .warn
        case .off, .noSwitch, .installationUnknown: .plain
        }
    }
}

extension McpOff {
    /// Treats the status as unknown when evidence is insufficient. The list and detail view share this check.
    var isUnknown: Bool {
        [.unknownConfig, .unknownRequirements, .unknownPolicy, .needsConfirmation, .unknownLocalTrust].contains(self)
    }

    /// The status heading shared by the list and detail view. A failed read leaves the status unknown.
    var label: String {
        switch self {
        case .disabled, .pluginDisabled, .disabledHere: String(localized: "Disabled")
        case .replaced, .overridden: String(localized: "Overridden")
        case .notApproved: String(localized: "Approval required")
        case .needsConfirmation: String(localized: "Confirmation required")
        case .rejected: String(localized: "Rejected")
        case .managedOnly, .requirement, .denied, .notAllowed, .pluginOnly: String(localized: "Blocked by policy")
        case .urlWithoutType, .invalidManaged: String(localized: "Invalid declaration")
        case .unknownLocalTrust, .unknownConfig, .unknownRequirements, .unknownPolicy: String(localized: "Status unknown")
        }
    }

    /// Explains in the detail column why the MCP server didn't load.
    var reason: String {
        switch self {
        case .managedOnly:
            String(localized: "The administrator's managed-mcp.json allows only its own servers")
        case .replaced:
            String(
                localized:
                    "The administrator provides a server of this name or at this address, which takes precedence")
        case .disabled:
            String(localized: "enabled = false is written beside it")
        case .pluginDisabled:
            String(localized: "Turned off in this plugin's MCP settings")
        case .requirement:
            String(localized: "The administrator's requirements exclude this server")
        case .unknownConfig:
            String(localized: "An active configuration file could not be read")
        case .unknownRequirements:
            String(localized: "The administrator's requirements could not be read, so this server's status is unknown")
        case .denied:
            String(localized: "A deniedMcpServers entry blocks this server")
        case .notAllowed:
            String(localized: "This server does not match the applicable allowedMcpServers entries")
        case .pluginOnly:
            String(localized: "The administrator's strictPluginOnlyCustomization setting blocks this server's source")
        case .unknownPolicy:
            String(localized: "Matching this server against the MCP policy requires the session environment")
        case .needsConfirmation:
            String(localized: "The cached managed server requires confirmation from the policy service for this session")
        case .invalidManaged:
            String(localized: "This managedMcpServers entry does not meet the documented remote server requirements")
        case .notApproved:
            String(localized: "No approval currently applies to this project server")
        case .unknownLocalTrust:
            String(localized: "The local settings' Git tracking state could not be read, so this server's approval is unknown")
        case .disabledHere:
            String(localized: "Turned off for this project (disabledMcpServers)")
        case .rejected:
            String(localized: "disabledMcpjsonServers names it")
        case .overridden:
            String(localized: "Another configuration takes precedence, such as a server with the same name or address")
        case .urlWithoutType:
            String(
                localized:
                    "It has a url but no type, so Claude Code reads it as a local server, finds no command and skips it")
        }
    }
}

extension HookOff {
    /// Shows the status as unknown when there's too little evidence to confirm that the hook is disabled.
    var isUnknown: Bool {
        [.unknownRequirements, .unknownPluginOrder, .unknownHttpUrl, .unknownConfig, .unknownProjectHookTrust].contains(self)
    }

    /// The status heading shared by the list and detail view. A failed read leaves the status unknown.
    var label: String {
        isUnknown ? String(localized: "Status unknown") : String(localized: "Doesn't run")
    }

    /// Combines the status and reason in one sentence in the list. A hook that's just switched off needs only "Doesn't
    /// run".
    var sentence: String { self == .disabled ? label : "\(label) · \(reason)" }

    /// Explains in the detail column why the hook doesn't run.
    var reason: String {
        switch self {
        case .pluginNameTaken:
            String(localized: "Another enabled plugin with the same name registers these hooks")
        case .unknownPluginOrder:
            String(localized: "The loading order of these same-named plugins cannot be confirmed from local settings")
        case .pluginOnly:
            String(localized: "The administrator's strictPluginOnlyCustomization setting blocks this hook's source")
        case .managedSource:
            String(localized: "The selected administrator source supplies the hooks")
        case .invalidType:
            String(localized: "The required hook type is missing or unsupported")
        case .disableAllHooks:
            String(localized: "disableAllHooks is on in the settings")
        case .disabled:
            String(localized: "Off")
        case .allowManagedHooksOnly:
            String(localized: "The administrator's allowManagedHooksOnly lets only their own hooks run")
        case .httpUrlBlocked:
            String(localized: "The hook URL is outside the allowed list")
        case .unknownHttpUrl:
            String(localized: "The hook URL cannot be confirmed from saved settings")
        case .componentInactive:
            String(localized: "The Skill or subagent that defines this hook isn't loaded")
        case .pluginAgentHooks:
            String(localized: "Claude Code skips hooks declared in plugin subagent files")
        case .needsAgentTrust:
            String(localized: "Trust the folder that defines this subagent to allow its hooks")
        case .unknownProjectHookTrust:
            String(localized: "This project Skill's hooks depend on how the session was started")
        case .unknownConfig:
            String(localized: "An active configuration file could not be read")
        case .featureOff:
            String(localized: "hooks = false in [features] turns hooks off")
        case .codexManagedOnly:
            String(localized: "The administrator's allow_managed_hooks_only lets only their own hooks run")
        case .unknownRequirements:
            String(localized: "The administrator's requirements could not be read, so this hook's status is unknown")
        }
    }
}

extension AgentSkip {
    /// The definition itself is invalid. A diagnostic already appears below this row.
    var isDefinitionError: Bool {
        switch self {
        case .badName, .headerTooLarge, .noDescription, .noRequiredName, .noInstructions: true
        case .pluginOnly, .noName, .sharedName, .overridden: false
        }
    }

    /// Explains why the subagent doesn't load, both under "Written, but not loaded" and in the detail column.
    var reason: String {
        switch self {
        case .pluginOnly:
            String(localized: "The administrator's strictPluginOnlyCustomization setting blocks this subagent's source")
        case .noName:
            String(localized: "No name in its header, so Claude Code treats the file as documentation")
        case .badName:
            String(localized: "Its name starts with -, has a colon, or is over 256 characters")
        case .headerTooLarge:
            String(localized: "Its frontmatter is larger than 64 KB")
        case .noDescription:
            String(localized: "It has a name but no description")
        case .noRequiredName:
            String(localized: "No name, which every agent file must have")
        case .noInstructions:
            String(localized: "It has no developer_instructions, which every agent file must have")
        case .sharedName:
            String(
                localized:
                    "Several files in this folder define an agent of this name. Only one is loaded, and the docs don't say which")
        case .overridden:
            String(localized: "Another agent of this name takes precedence")
        }
    }
}

extension ConfigIgnored {
    /// Explains why Codex ignores `key` in the project configuration.
    func reason(key: String) -> String {
        switch self {
        case .notInProject:
            String(localized: "\(key) written in a project's config has no effect")
        case .mainCheckoutHooks:
            String(localized: "Codex reads this worktree’s hooks from the main checkout")
        case .untrusted:
            String(localized: "Loading this folder’s .codex/ configuration requires trust")
        case .unmanagedPreference:
            String(localized: "This system preference is not enforced by the administrator")
        case .managedProviders:
            String(localized: "The administrator limits providers, so \(key) from this file isn’t used")
        case .otherPermissions:
            String(localized: "Permissions are set by default_permissions or sandbox_mode, whichever is in the highest-priority file")
        }
    }
}

extension MemoryOff {
    /// Distinguishes an explicit false value in the project approval field from the absence of a usable record. Neither
    /// implies what the user did.
    var instructionHeading: String {
        switch self {
        case .externalApproval: String(localized: "External import approval unconfirmed")
        case .externalApprovalFalse: String(localized: "External imports not approved")
        default: String(localized: "Not selected by configuration")
        }
    }

    /// The reason the file settings disable these instructions. The instructions list and detail view share this
    /// result.
    var reason: String {
        switch self {
        case .disabled: String(localized: "Auto memory is turned off")
        case .excluded: String(localized: "claudeMdExcludes matches this file, its link target or an importer")
        case .externalApproval:
            String(localized: "No approval for external imports was found for this project. Check /memory in Claude Code.")
        case .externalApprovalFalse:
            String(localized: "Claude Code records this project’s external import approval as false. Check /memory for details.")
        case .externalRulePaths: String(localized: "Rules linked outside the working directory cannot use paths, even with approval.")
        case .unsupportedVersion: String(localized: "Direct AGENTS.md support requires Claude Code 2.1.277 or later")
        case .instructionMode: String(localized: "The current instruction mode excludes this file or its importer")
        case .restrictedDirectory:
            String(localized: "blockReadsOutsideWorkingDirectories blocks the memory directory chosen by this project")
        case .untrusted:
            String(localized: "This project is marked as untrusted, so its instructions are skipped")
        case .byteLimit:
            String(localized: "The instruction byte limit has been reached")
        }
    }
}

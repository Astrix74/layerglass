// For tools whose configuration comes from files, enums represent category, scope, status and reason. Lists and details
// share the English and Chinese text for each value here. Adding a value in the core causes a compile error here so
// translations can't be missed.

import Foundation

extension DeclarationCategory {
    /// The category name used in the official documentation.
    var label: String {
        switch self {
        case .agentSettings: String(localized: "Agent settings")
        case .agents: String(localized: "Agents")
        case .commands: String(localized: "Commands")
        case .extensions: String(localized: "Extensions")
        case .gateway: String(localized: "Gateway")
        case .hooks: String(localized: "Hooks")
        case .includedConfiguration: String(localized: "Included configuration")
        case .instructions: String(localized: "Instructions")
        case .keyboardShortcuts: String(localized: "Keyboard shortcuts")
        case .languageServers: String(localized: "Language servers")
        case .mcp: String(localized: "MCP")
        case .models: String(localized: "Models")
        case .permissions: String(localized: "Permissions")
        case .plugins: String(localized: "Plugins")
        case .providers: String(localized: "Providers")
        case .rules: String(localized: "Rules")
        case .settings: String(localized: "Settings")
        case .skills: String(localized: "Skills")
        case .systemPrompt: String(localized: "System prompt")
        case .terminalSettings: String(localized: "Terminal settings")
        case .tools: String(localized: "Tools")
        case .workflows: String(localized: "Workflows")
        }
    }
}

extension DeclarationScope {
    /// The source's scope level, used as a group heading.
    var label: String {
        switch self {
        case .compatibility: String(localized: "Compatibility")
        case .configured: String(localized: "Configured")
        case .configuredWorkspace: String(localized: "Configured workspace")
        case .defaultWorkspace: String(localized: "Default workspace")
        case .managed: String(localized: "Administrator")
        case .parent: String(localized: "Parent")
        case .personal: String(localized: "Personal")
        case .project: String(localized: "Project")
        case .system: String(localized: "System")
        }
    }
}

extension DeclarationState {
    var label: String {
        switch self {
        case .declared: String(localized: "Declared")
        case .selected: String(localized: "Selected")
        case .disabled: String(localized: "Disabled")
        case .overridden: String(localized: "Overridden")
        case .invalid: String(localized: "Invalid")
        case .unconfirmed: String(localized: "Unconfirmed")
        }
    }
}

extension DeclarationRelationKind {
    /// The relationship heading in details, followed by the related items.
    var label: String {
        switch self {
        case .overriddenBy: String(localized: "Overridden by")
        case .overrides: String(localized: "Overrides")
        case .mergedWith: String(localized: "Combined with")
        case .switchedOffBy: String(localized: "Turned off in")
        case .importedBy: String(localized: "Imported by")
        case .imports: String(localized: "Imports")
        case .sameName: String(localized: "Same name")
        case .dependsOn: String(localized: "Depends on")
        }
    }
}

extension Declaration {
    /// The status label. Keys the current version doesn't read haven't been turned off, so they get a separate label.
    /// Items disabled only in this project are also labeled separately from those disabled by a personal setting.
    var statusText: String {
        if state == .disabled, reason == .notRead { return String(localized: "Not read") }
        if state == .disabled, scope == .project { return String(localized: "Disabled for this project") }
        return state.label
    }

    /// The status tag beside a list or detail heading. As in the Claude Code and Codex lists, items expected to take
    /// full effect have no tag.
    var stateTag: RowTag? {
        switch state {
        case .selected:
            reason == .truncated ? RowTag(text: String(localized: "Partly read"), style: .warn) : nil
        case .declared: RowTag(text: String(localized: "Not checked"))
        case .disabled, .overridden, .invalid, .unconfirmed: RowTag(text: statusText, style: .warn)
        }
    }

    /// Explains why the item doesn't take effect as usual and identifies the file responsible when possible. Omits the
    /// explanation for items that take effect normally or haven't been checked yet.
    func explanation(index: ReportIndex) -> String? {
        switch state {
        case .selected: return reason == .truncated ? reason.label : nil
        case .declared: return nil
        case .disabled, .overridden, .invalid, .unconfirmed: break
        }
        if let problem { return problem.summary }
        if state == .disabled, reason == .declaredHere { return String(localized: "Turned off where it is written") }
        guard let other = relations.first, let path = index.files[other.file]?.path else { return reason.label }
        return switch other.kind {
        case .overriddenBy: String(localized: "Uses \(path)")
        case .switchedOffBy: String(localized: "Turned off in \(path)")
        case .dependsOn where reason == .incompleteSource: String(localized: "\(path) could not be read in full")
        case .overrides, .mergedWith, .importedBy, .imports, .sameName, .dependsOn: reason.label
        }
    }
}

extension DeclarationReason {
    /// The evidence for this status.
    var label: String {
        switch self {
        case .declaredHere: String(localized: "Declared here")
        case .builtInFirst: String(localized: "The tool's own item of the same name is used")
        case .empty: String(localized: "The file is empty, so the tool skips it")
        case .entryPointRequired: String(localized: "Entry point required")
        case .higherPriority: String(localized: "Higher priority")
        case .ignoredCompatibilityFile: String(localized: "Ignored compatibility file")
        case .includedFiles: String(localized: "Included files")
        case .incompleteSource: String(localized: "Incomplete source")
        case .inheritedConnection: String(localized: "Inherited connection")
        case .invalidDeclaration: String(localized: "Invalid declaration")
        case .invalidSibling: String(localized: "Not used because something loaded with it is invalid")
        case .linkNotLoaded: String(localized: "The tool does not load this link")
        case .linkOutsideAuthorizedScope: ReferenceProblem.outsideScope.summary
        case .linkSupportUnknown: String(localized: "It is unclear whether this tool follows this link")
        case .loadingNotChecked: String(localized: "Declaration found. Loading has not been checked.")
        case .malformed: String(localized: "The file has an error and can't be parsed")
        case .manifestFilter: String(localized: "Manifest filter")
        case .merged: String(localized: "Combined with other declarations of the same name")
        case .missingConnection: String(localized: "Missing connection")
        case .missingEntry: String(localized: "The plugin has no entry file to run")
        case .multipleHardLinks: ReferenceProblem.multipleLinks.summary
        case .notRead: String(localized: "Current versions of the tool do not read this")
        case .optionRequired: String(localized: "An option this plugin needs has not been filled in")
        case .otherSystem: String(localized: "Only for another operating system")
        case .outsideScope: String(localized: "Outside scope")
        case .overLimit: String(localized: "Past the number of items the tool loads from one place")
        case .runtimeRequired: String(localized: "Runtime required")
        case .switchedOff: String(localized: "Turned off in settings")
        case .tooLarge: String(localized: "The tool skips files this large")
        case .trustRequired: String(localized: "Trust required")
        case .truncated: String(localized: "The tool reads only the beginning of this file")
        case .unsafePermissions: String(localized: "The file's owner or permissions do not meet the tool's requirements")
        case .unsupportedFormat: String(localized: "Can't tell whether this format is accepted")
        }
    }
}

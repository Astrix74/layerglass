// Reports, windows, and standalone bridge tests share tool IDs. The built-in registry manages numeric IDs. Legacy
// accessibility identifiers use the preference key.

extension ToolId: CustomStringConvertible {
    /// The ID for native pages specific to Claude.
    static let claudeCode = ToolId(code: 1)
    /// The ID for native pages specific to Codex.
    static let codex = ToolId(code: 2)

    /// Preserves legacy accessibility identifiers. New adapters also derive their names from the same stable key.
    public var description: String { toolKey(tool: self) }
}

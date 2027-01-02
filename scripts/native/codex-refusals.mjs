// Covers forms that cause Codex to reject the entire configuration and forms that look wrong but still parse. The
// actual program and Layerglass must agree.

/** A snippet of personal configuration and whether Codex rejects it. */
const PERSONAL = [
  ['model = "x"', false],
  ["model = 5", true],
  ["model = ", true],
  ['model_verbosity = "loud"', true],
  ["typo = 1", false],
  ["history = []", false],
  ["tui.status_line_provider = 5", false],
  ['profile = "work"', true],
  ['model_provider = "nowhere"', true],
  ['[model_providers.proxy]\nbase_url = "https://proxy.invalid"', true],
  ['tui.keymap.global.open_transcript = "ctrl+s"', true],
  // Servers and hooks.
  ['[mcp_servers.docs]\nargs = ["x"]', true],
  ["[mcp_servers.docs]\nenabled = false", true],
  ['[mcp_servers.docs]\ncommand = "x"\nurl = "https://docs.invalid"', true],
  ['[mcp_servers.docs]\ncommand = ""', false],
  ['[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = "command"', true],
  ['[[hooks.Stop]]\nmatcher = "x"', false],
  ['[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = "prompt"', false],
  // Permission settings and instruction files.
  ['[permissions.dev]\ndescription = "x"', true],
  ['sandbox_mode = "read-only"\n[permissions.dev]\ndescription = "x"', false],
  ['default_permissions = "dev"\n[permissions.dev]\nextends = ":workspace"', false],
  ['default_permissions = "dev"\n[permissions.dev]\nextends = "nowhere"', true],
  ['default_permissions = "nowhere"', true],
  ['model_instructions_file = "nowhere.md"', true],
];

/**
 * Personal configuration, configuration for a trusted project, and whether Codex rejects the merged result in that
 * project.
 */
const PROJECT = [
  ['model_verbosity = "loud"', 'model_verbosity = "low"', false],
  ['model = "x"', "model = 5", true],
  ['model = "x"', "notify = 5", false],
  ['[mcp_servers.docs]\nargs = ["x"]', '[mcp_servers.docs]\ncommand = "x"', false],
  ['[mcp_servers.docs]\ncommand = "x"', '[mcp_servers.docs]\nurl = "https://docs.invalid"', true],
  ["[hooks]\nStop = 5", "[hooks]\nStop = []", false],
  ['default_permissions = "nowhere"', 'sandbox_mode = "read-only"', false],
  ['[shell_environment_policy]\nfilters = { "A*" = "include" }', '[shell_environment_policy]\nexclude = ["B*"]', false],
];

/** All cases to compare. The `project` field is empty when there's no project configuration. */
export const REFUSALS = [
  ...PERSONAL.map(([personal, refused]) => ({ personal, project: undefined, refused })),
  ...PROJECT.map(([personal, project, refused]) => ({ personal, project, refused })),
];

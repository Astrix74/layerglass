//! Comparison units and value requirements for OpenCode settings. Legacy forms come before current
//! forms in the order defined by
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts>.
use super::providers::{legacy_provider, provider};
use super::values::*;
use crate::format::shape::{
    Shape::{self, *},
    field, required,
};
use crate::model::declaration::Category;
use Check::*;
use Mode::*;

#[cfg(test)]
#[path = "../../../tests/unit/tools/opencode/schema.rs"]
mod tests;

/// OpenCode validates a single value or selects valid items from a list individually.
#[derive(Clone, Copy)]
pub(super) enum Check {
    Value(Shape),
    Special(fn(&serde_json::Value) -> bool),
    Items(Shape),
}

/// Determines which comparison a setting participates in. Identical strings mean different forms
/// share a comparison unit.
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Field,
    Latest(&'static str),
    Alias(&'static str),
    Append(&'static str),
    Provider,
    Reference,
    Formatter,
    EmptyFormatter,
    Flag,
    InactiveFlag,
    Timeout,
    LegacyTimeout,
    Update,
    Relay,
    Title,
    Ignored,
    Extension(Category),
    Plugin,
    Unknown,
}

const BOOL: Check = Value(Switch);
const TEXT: Check = Value(Text);
const POS: Check = Value(PositiveWhole);
const OFF: Mode = Ignored;
const AGENT: Mode = Extension(Category::Agents);
const COMMAND: Mode = Extension(Category::Commands);
const SKILL: Mode = Extension(Category::Skills);
const SERVER: Mode = Extension(Category::Mcp);
const PERMISSIONS: Mode = Append("permissions");
const POLICIES: Mode = Append("policies");
const WARMING: Mode = Latest("warming");
const OUTPUT: Mode = Latest("tool_output");
const VIDEO: Mode = Latest("experimental.video_generate");
const IMAGE: Mode = Latest("experimental.image_generate");

/// Registers original names from the catalog. Also keeps keys found only in migration code and
/// parent keys that accept values directly.
pub(super) const RULES: &[(&str, Check, Mode)] = &[
    ("shell", TEXT, Field),
    ("model", Special(model), Field),
    ("small_model", Special(short_model), Title),
    ("default_agent", TEXT, Field),
    ("timezone", TEXT, Field),
    ("automations", BOOL, Field),
    ("snapshot", BOOL, Alias("snapshots")),
    ("snapshots", BOOL, Field),
    (
        "autoupdate",
        Value(OneOf(&[Switch, Word(&["notify"])])),
        Update,
    ),
    (
        "update",
        Value(Word(&["auto", "notify", "disable"])),
        Update,
    ),
    ("autoshare", BOOL, OFF),
    ("share", Value(Word(&["manual", "auto", "disabled"])), OFF),
    ("enterprise.url", TEXT, OFF),
    ("username", TEXT, OFF),
    ("websearch", Special(is_false), Latest("websearch")),
    ("websearch.provider", TEXT, Latest("websearch")),
    ("warming", BOOL, WARMING),
    ("warming.prompt", TEXT, WARMING),
    ("warming.interval", Special(interval), WARMING),
    ("warming.duration", Special(duration), WARMING),
    ("tool_output.max_lines", POS, OUTPUT),
    ("tool_output.max_bytes", POS, OUTPUT),
    ("worktree.directory", Special(directory), Field),
    (
        "attachment.image.auto_resize",
        BOOL,
        Latest("media.image.auto_resize"),
    ),
    (
        "attachment.image.max_height",
        POS,
        Latest("media.image.max_height"),
    ),
    (
        "attachment.image.max_width",
        POS,
        Latest("media.image.max_width"),
    ),
    (
        "attachment.image.max_base64_bytes",
        POS,
        Latest("media.image.max_base64_bytes"),
    ),
    ("media.image.auto_resize", BOOL, Field),
    ("media.image.max_height", POS, Field),
    ("media.image.max_width", POS, Field),
    ("media.image.max_base64_bytes", POS, Field),
    ("compaction.auto", BOOL, Field),
    ("compaction.background", BOOL, Field),
    (
        "compaction.reserved",
        Special(buffer),
        Alias("compaction.buffer"),
    ),
    ("compaction.buffer", Special(buffer), Field),
    (
        "compaction.preserve_recent_tokens",
        Value(Count),
        Alias("compaction.keep.tokens"),
    ),
    ("compaction.keep.tokens", Value(Count), Field),
    ("experimental.mcp_timeout", POS, LegacyTimeout),
    ("mcp.timeout", POS, Timeout),
    ("mcp.timeout.startup", POS, Field),
    ("mcp.timeout.catalog", POS, Field),
    ("mcp.timeout.execution", POS, Field),
    ("provider.<name>", Special(legacy_provider), Provider),
    ("providers.<name>", Special(provider), Provider),
    ("reference.<name>", Value(REFERENCE), Reference),
    ("references.<name>", Value(REFERENCE), Reference),
    ("identities.<name>", Value(IDENTITY), Field),
    ("formatter", BOOL, Formatter),
    ("formatter.<name>", Value(FORMATTER), Formatter),
    ("lsp", BOOL, OFF),
    ("lsp.<name>", Special(lsp), OFF),
    ("tools.<name>", BOOL, PERMISSIONS),
    ("permission", Value(EFFECT), PERMISSIONS),
    ("permission.<name>", Special(legacy_permission), PERMISSIONS),
    ("permissions", Items(PERMISSION), PERMISSIONS),
    ("enabled_providers", Items(Text), POLICIES),
    ("disabled_providers", Items(Text), POLICIES),
    ("experimental.policies", Items(POLICY), POLICIES),
    ("policies", Items(POLICY), POLICIES),
    ("watcher.ignore", Items(Text), Append("watcher.ignore")),
    ("experimental.all_flags", BOOL, Field),
    ("experimental.part_rows", BOOL, Flag),
    ("experimental.subagent_depth", Value(Count), Flag),
    ("experimental.image_generate", BOOL, IMAGE),
    ("experimental.image_generate.model", Special(model), IMAGE),
    ("experimental.video_generate", BOOL, VIDEO),
    ("experimental.video_generate.model", Special(model), VIDEO),
    ("experimental.video_generate.duration", POS, VIDEO),
    ("experimental.machine_relays", Special(relays), Relay),
    (
        "experimental.location_idle_timeout",
        Special(idle_timeout),
        Field,
    ),
    ("experimental.todo", BOOL, Flag),
    ("experimental.media_blob", BOOL, Flag),
    ("experimental.session_asset", BOOL, Flag),
    ("experimental.artifacts", BOOL, Flag),
    ("experimental.console_watches", BOOL, Flag),
    ("experimental.model_promotions", BOOL, Flag),
    ("experimental.model_speeds", BOOL, Flag),
    ("experimental.full_codemode", BOOL, Flag),
    ("experimental.codemode_repl", BOOL, Flag),
    ("experimental.codemode_agents", BOOL, Flag),
    ("experimental.machines", BOOL, Flag),
    ("experimental.home_memory", BOOL, Flag),
    ("experimental.project_overlay", BOOL, Flag),
    ("experimental.sqlite_fts", BOOL, Flag),
    ("experimental.portkey", BOOL, Flag),
    ("experimental.bifrost", BOOL, Flag),
    ("experimental.browser_stream_tunnel", BOOL, Flag),
    ("experimental.rich_media", BOOL, Flag),
    ("experimental.mcp_apps", BOOL, Flag),
    ("experimental.no_project", BOOL, Flag),
    ("experimental.sidebar_multi_select", BOOL, Flag),
    ("experimental.subagent_join", BOOL, Flag),
    ("experimental.codemode_shell_timeout", BOOL, Flag),
    ("experimental.compaction_jobs", BOOL, Flag),
    ("experimental.litellm_gateways", BOOL, Flag),
    ("experimental.portable_shell_scanner", BOOL, InactiveFlag),
    ("experimental.codemode_vm", BOOL, InactiveFlag),
    ("experimental.session_tools", BOOL, InactiveFlag),
    ("experimental.opencode_api", BOOL, InactiveFlag),
    ("theme", Value(Any), OFF),
    ("logLevel", Value(Any), OFF),
    ("layout", Value(Any), OFF),
    ("server", Value(Any), OFF),
    ("server.port", Value(Any), OFF),
    ("server.hostname", Value(Any), OFF),
    ("server.mdns", Value(Any), OFF),
    ("server.mdnsDomain", Value(Any), OFF),
    ("server.cors", Value(Any), OFF),
    ("subagent_depth", Value(Any), OFF),
    ("compaction.prune", Value(Any), OFF),
    ("compaction.tail_turns", Value(Any), OFF),
    ("experimental.automations", Value(Any), OFF),
    ("experimental.schedules", Value(Any), OFF),
    ("experimental.disable_paste_summary", Value(Any), OFF),
    ("experimental.batch_tool", Value(Any), OFF),
    ("experimental.openTelemetry", Value(Any), OFF),
    ("experimental.primary_tools", Value(Any), OFF),
    ("experimental.continue_loop_on_deny", Value(Any), OFF),
    ("agent.<name>", Value(Any), AGENT),
    ("mode.<name>", Value(Any), AGENT),
    ("agents.<name>", Value(Any), AGENT),
    ("command.<name>", Value(Any), COMMAND),
    ("commands.<name>", Value(Any), COMMAND),
    ("mcp.servers.<name>", Value(Any), SERVER),
    ("mcp.<name>", Value(Any), SERVER),
    (
        "instructions",
        Items(Text),
        Extension(Category::Instructions),
    ),
    ("skills", Items(Text), SKILL),
    ("skills.paths", Items(Text), SKILL),
    ("skills.urls", Items(Text), SKILL),
    ("plugin", Special(legacy_plugin), Plugin),
    ("plugins", Value(PLUGIN), Plugin),
];

impl Check {
    /// Callers pass list items individually and all other values in full.
    pub(super) fn accepts(self, value: &serde_json::Value) -> bool {
        match self {
            Self::Value(shape) | Self::Items(shape) => {
                crate::format::shape::fits(value, &shape, &mut Vec::new())
            }
            Self::Special(check) => check(value),
        }
    }
}

/// Field types for the global cli.json. Apart from migrating legacy names, OpenCode validates the
/// file as a whole.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/tui/src/config/index.tsx#L19-L273>
const SHOW: Shape = Word(&["show", "hide"]);
const SPINNER: Shape = Word(&[
    "block-soft-slide",
    "block-soft-sweep",
    "block-low-comet",
    "block-low-duet",
    "block-shuttle",
    "block-bridge",
    "block-squeeze",
    "small-toggle",
    "square-toggle",
    "grow-shrink",
    "quadrant-orbit",
    "crosshatch",
    "density-wave",
    "seed",
]);
const STROKE: Shape = object(&[
    required("name", Text),
    field("ctrl", Switch),
    field("shift", Switch),
    field("meta", Switch),
    field("super", Switch),
    field("hyper", Switch),
]);
const BINDING: Shape = OneOf(&[
    Text,
    STROKE,
    object(&[
        required("key", OneOf(&[Text, STROKE])),
        field("event", Word(&["press", "release"])),
        field("preventDefault", Switch),
        field("fallthrough", Switch),
    ]),
]);

pub(super) const TERMINAL: &[(&str, Shape)] = &[
    ("theme.name", Text),
    ("theme.mode", Word(&["system", "dark", "light"])),
    ("animations", Switch),
    (
        "cursor.style",
        Word(&["block", "underline", "line", "default"]),
    ),
    ("cursor.blinking", Switch),
    ("scroll.speed", Between(0.001, f64::MAX)),
    ("scroll.acceleration", Switch),
    ("prompt.editor", Switch),
    ("prompt.paste", Word(&["compact", "full"])),
    ("prompt.image_preview", Switch),
    ("prompt.hints", Switch),
    ("mouse", Switch),
    ("session.sidebar", Word(&["auto", "hide"])),
    ("session.scrollbar", Switch),
    ("session.submit_scroll", Word(&["bottom", "keep"])),
    ("session.thinking", SHOW),
    ("session.grouping", Word(&["auto", "none"])),
    ("session.verbosity", Word(&["low", "medium", "high"])),
    ("session.image_preview", Switch),
    ("session.tps", Switch),
    ("session.markdown", Word(&["source", "rendered"])),
    ("session.new_location", Word(&["launch", "inherit"])),
    ("session.permissions", Word(&["prompt", "autoaccept"])),
    ("tabs.mode", Word(&["auto", "on", "off"])),
    ("tabs.enabled", Switch),
    ("tabs.scope", Word(&["global", "cwd"])),
    ("tabs.layout", Word(&["horizontal", "vertical"])),
    ("tabs.indicators", Word(&["status", "numbers"])),
    (
        "diffs.source",
        Word(&["working", "branch", "committed", "turn"]),
    ),
    ("diffs.wrap", Word(&["word", "none"])),
    ("diffs.tree", Switch),
    ("diffs.single", Switch),
    ("diffs.fullscreen", Switch),
    ("diffs.view", Word(&["auto", "split", "unified"])),
    ("attention.notifications", Switch),
    ("attention.sound", Switch),
    ("attention.volume", Between(0.0, 1.0)),
    ("attention.sound_pack", Text),
    ("attention.sounds.default", Text),
    ("attention.sounds.question", Text),
    ("attention.sounds.permission", Text),
    ("attention.sounds.error", Text),
    ("attention.sounds.done", Text),
    ("attention.sounds.subagent_done", Text),
    ("highlights", Switch),
    ("terminal.title", Switch),
    (
        "terminal.copy",
        Word(&["manual", "select", "primary", "both"]),
    ),
    ("terminal.copy_on_select", Switch),
    ("mini.thinking", SHOW),
    ("mini.tools", SHOW),
    ("mini.shell_output", SHOW),
    ("mini.turn_summary", SHOW),
    ("mini.footer", SHOW),
    ("mini.splash", SHOW),
    ("mini.work_spinner", SPINNER),
    ("mini.mono", Switch),
    ("mini.replay", Switch),
    ("mini.replay_limit", PositiveWhole),
    ("keybinds.<name>", OneOf(&[BINDING, List(&BINDING, 0)])),
    ("leader.timeout", PositiveWhole),
    ("plugins", List(&PLUGIN, 0)),
    ("debug.devtools", Switch),
    ("debug.timing", Switch),
    ("debug.turn_tokens", OneOf(&[Switch, Word(&["verbose"])])),
    ("experimental.<name>", Switch),
];

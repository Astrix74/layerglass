//! The terminal validates the entire file first, then handles options that can fall back
//! independently.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/src/tui/config.ts#L231-L272>
use super::{
    configs::Configs,
    rows,
    schema::{TEXTS, object},
    texts::TERMINAL,
    toml::{self, Loaded},
};
use crate::format::shape::{Shape, field, fits};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};
use serde_json::Value;

const FILE: Shape = object(&[
    field("theme", Shape::Text),
    field("tui_mode", Shape::Text),
    field("copy_on_select", Shape::Switch),
    field("render_latex", Shape::Switch),
    field("disable_paste_burst", Shape::Switch),
    field("cache_expiry_hint", Shape::Switch),
    field("disable_feedback_survey", Shape::Switch),
    field("auto_session_title", Shape::Switch),
    field("editor", object(&[field("command", Shape::Text)])),
    field(
        "notifications",
        object(&[
            field("enabled", Shape::Switch),
            field(
                "notification_condition",
                Shape::Word(&["unfocused", "always"]),
            ),
        ]),
    ),
    field("upgrade", object(&[field("auto_install", Shape::Switch)])),
    field(
        "status_line",
        object(&[field("items", TEXTS), field("command", Shape::Text)]),
    ),
    field("markdown", object(&[field("mermaid", Shape::Text)])),
    field("transcript", object(&[])),
]);

/// If one of these values is invalid, only that option falls back to its default.
fn accepted(name: &str, value: &Value) -> bool {
    let shape = match name {
        "tui_mode" => Shape::Word(&["regular", "fullscreen"]),
        "wheel_scroll_lines" => Shape::OneOf(&[Shape::Word(&["auto"]), Shape::PositiveWhole]),
        "follow_up_behavior" => Shape::Word(&["queue", "steer"]),
        "markdown.mermaid" => Shape::Word(&["off", "final"]),
        "transcript.thinking" => Shape::Word(&["grouped", "ungrouped"]),
        "transcript.tool_call_density" => {
            Shape::Word(&["compact", "balanced", "detailed", "ungrouped"])
        }
        _ => return true,
    };
    fits(value, &shape, &mut Vec::new())
}

/// Registers terminal preferences and checks whether the main configuration and terminal mode allow
/// them.
pub(super) fn apply(scan: &mut Discovery<'_>, file: usize, configs: &Configs) {
    let Loaded::Used(doc) = toml::read(scan, file, &Shape::Any) else {
        return;
    };
    let mut wrong = Vec::new();
    let valid = fits(&doc.data, &FILE, &mut wrong);
    rows::each(&TERMINAL, &doc.data, |path, value| {
        let name = path.join(".");
        let (state, reason) = if !accepted(&name, value) {
            (State::Invalid, Reason::InvalidDeclaration)
        } else if !valid {
            rows::broken(path, &wrong, &FILE, value)
        } else {
            rows::status(&TERMINAL, path)
        };
        let mut fact = Fact::new(
            Category::TerminalSettings,
            &name,
            state,
            reason,
            doc.at(path),
        );
        fact.documented = Some(path.iter().copied().map(str::to_owned).collect());
        if state == State::Selected {
            let regular = doc.data.get("tui_mode").and_then(Value::as_str) == Some("regular");
            let off = match path {
                ["copy_on_select" | "wheel_scroll_lines"] | ["transcript", _] => regular,
                ["notifications", "notification_condition"] => {
                    doc.data.pointer("/notifications/enabled") == Some(&Value::Bool(false))
                }
                ["status_line", "items"] => doc
                    .data
                    .pointer("/status_line/command")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty()),
                _ => false,
            };
            if off {
                fact.set(State::Disabled, Reason::SwitchedOff, Some(file));
            }
            if matches!(
                name.as_str(),
                "disable_feedback_survey" | "auto_session_title"
            ) {
                if let Some((config, setting)) = configs.effective(path) {
                    if name == "disable_feedback_survey" {
                        fact.set(State::Overridden, Reason::HigherPriority, Some(config.file));
                        if let Some(other) = scan.catalog.files[config.file]
                            .facts
                            .iter_mut()
                            .find(|f| f.key == name && f.reason == Reason::DeclaredHere)
                        {
                            other.set(State::Selected, Reason::HigherPriority, Some(file));
                        }
                    } else if setting == &Value::Bool(false) {
                        fact.set(State::Disabled, Reason::SwitchedOff, Some(config.file));
                    } else {
                        fact.set(State::Selected, Reason::Merged, Some(config.file));
                        if let Some(other) = scan.catalog.files[config.file]
                            .facts
                            .iter_mut()
                            .find(|f| f.key == name && f.reason == Reason::DeclaredHere)
                        {
                            other.set(State::Selected, Reason::Merged, Some(file));
                        }
                    }
                } else if configs.unread.is_some() {
                    fact.set(State::Unconfirmed, Reason::IncompleteSource, configs.unread);
                }
            }
        }
        scan.record(file, fact);
    });
}

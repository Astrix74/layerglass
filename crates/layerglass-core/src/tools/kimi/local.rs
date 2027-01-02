//! Checks additional directories in the project configuration first, then reads permission rules
//! separately for trusted projects. See
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/persistence/backends/node-fs/projectLocalConfigService.ts#L17-L23>
//! and
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/projectPermissionRulesService.ts#L65-L74>.
use super::schema::{self, TEXTS, object};
use super::{
    policy::Policy,
    rows,
    settings::blocked_permission,
    texts::SETTINGS,
    toml::{self, Loaded},
    trust::Trust,
};
use crate::format::shape::{Shape, field, fits, required};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};

const WORKSPACE: Shape = object(&[required("additional_dir", TEXTS)]);
const RULES: Shape = Shape::List(
    &object(&[
        required("decision", Shape::Word(&["allow", "deny", "ask"])),
        required("pattern", Shape::Filled),
        field("reason", Shape::Text),
        field("scope", Shape::Word(&["project", "user"])),
    ]),
    0,
);

/// Lists all keys in the source. The format of permission rules doesn't affect additional
/// directories.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    file: usize,
    trust: &Trust,
    policy: &Policy,
    project: &super::directories::Project,
    extensions: &mut super::extensions::Extensions,
    managed: bool,
) {
    let Loaded::Used(doc) = toml::read(scan, file, &Shape::Any) else {
        return;
    };
    let valid = managed
        || doc
            .data
            .get("workspace")
            .is_none_or(|v| fits(v, &WORKSPACE, &mut Vec::new()));
    rows::each(&SETTINGS, &doc.data, |path, value| {
        let known = SETTINGS.find(path).is_some();
        let (state, reason, related) = match path {
            ["workspace", "additional_dir"] if managed => (State::Disabled, Reason::NotRead, None),
            ["workspace", ..] if !valid => (State::Invalid, Reason::InvalidDeclaration, None),
            ["workspace", "additional_dir"] => {
                let dirs = value.as_array().map(Vec::as_slice).unwrap_or_default();
                match super::configured::additional(
                    scan,
                    project,
                    Some(file),
                    dirs.iter().filter_map(serde_json::Value::as_str),
                    extensions,
                ) {
                    Some(reason) => (State::Unconfirmed, reason, None),
                    None => (State::Selected, Reason::DeclaredHere, None),
                }
            }
            ["permission", "rules"] if !valid => (State::Disabled, Reason::InvalidSibling, None),
            ["permission"] if !value.is_object() => {
                (State::Invalid, Reason::InvalidDeclaration, None)
            }
            ["permission", "rules"]
                if !fits(value, &RULES, &mut Vec::new())
                    || value.as_array().is_some_and(|items| {
                        items.iter().any(|rule| {
                            rule["pattern"]
                                .as_str()
                                .is_some_and(|text| !super::checks::valid_pattern(text))
                        })
                    }) =>
            {
                (State::Invalid, Reason::InvalidDeclaration, None)
            }
            ["permission", "rules"] if blocked_permission("rules", value, policy) => {
                (State::Disabled, Reason::SwitchedOff, policy.file())
            }
            ["permission", "rules"] => trust.state(),
            _ if known => (State::Disabled, Reason::NotRead, None),
            _ => (State::Declared, Reason::LoadingNotChecked, None),
        };
        let kind = if path[0] == "permission" {
            schema::category(path[0])
        } else {
            Category::Settings
        };
        let mut fact = Fact::new(kind, &path.join("."), state, reason, doc.at(path));
        fact.documented = Some(path.iter().copied().map(str::to_owned).collect());
        fact.related = related.map(|file| file as u32);
        scan.record(file, fact);
    });
}

//! Plugin hooks come from `hooks/hooks.json`, files listed in the manifest, or the manifest's own
//! `hooks` field. Once the plugin is enabled, hooks run without a separate trust grant. Unsupported
//! events are skipped. An invalid group affects only itself.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts>
use super::super::configs::Loaded;
use super::super::plugins::{Plugin, Plugins, Written, location};
use super::super::rules::read;
use super::{HERE, Source};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    json::{Document, pointer},
};
use serde_json::Value;

/// The key containing events in standalone hook files.
const HOOKS: &str = "/hooks";

/// Registers hooks from all plugins. Returns the manifest of the first enabled plugin with valid
/// hooks, which turns on the master hook switch.
pub(super) fn apply(scan: &mut Discovery<'_>, plugins: &Plugins) -> Option<usize> {
    let mut opened = None;
    for plugin in &plugins.list {
        let mut runs = false;
        for written in &plugin.hooks {
            runs |= match written {
                Written::Inline(at) => events(scan, plugin, plugin.file, &plugin.manifest, at),
                Written::File(file) => {
                    scan.catalog.files[*file].quiet = true;
                    match read(scan, *file) {
                        Loaded::Used(doc) => events(scan, plugin, *file, &doc, HOOKS),
                        _ => false,
                    }
                }
            };
        }
        if runs && plugin.closed.is_none() {
            opened = opened.or(Some(plugin.file));
        }
    }
    opened
}

/// Registers each plugin hook action from inline definitions and standalone files. One valid group
/// is enough to turn on the master switch.
fn events(
    scan: &mut Discovery<'_>,
    plugin: &Plugin,
    file: usize,
    doc: &Document,
    at: &str,
) -> bool {
    let Some(listed) = doc.data.pointer(at).and_then(Value::as_object) else {
        scan.record(
            file,
            Fact::new(
                Category::Hooks,
                "hooks",
                State::Invalid,
                Reason::InvalidDeclaration,
                location(doc, at),
            ),
        );
        return false;
    };
    let (state, reason, related) = plugin.closed.unwrap_or(HERE);
    let source = Source {
        file,
        doc,
        plugin: true,
        verdict: (
            state,
            reason,
            plugin
                .switched_off
                .or(related.filter(|&other| other != file)),
        ),
    };
    let mut valid = false;
    for (event, groups) in listed {
        let at = format!("{at}{}", pointer(&[event]));
        valid |= source.event(scan, event, groups, &at);
    }
    valid
}

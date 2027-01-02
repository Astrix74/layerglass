//! Portable manifests and OpenAI extensions for Codex plugins. The root manifest supplies the
//! portable identity and fixed components. The extension object replaces the compatibility manifest
//! in full. See "Plugin structure" and "Add OpenAI-specific metadata" in
//! <https://developers.openai.com/plugins/build/plugins>.

use super::super::config::{Value, plain};
use crate::format::json::Step;
use crate::format::shape::{Others, Shape, field, fits, required};
use crate::fs::disk::{self, Seen};
use crate::fs::paths;
use crate::model::Field;
use crate::model::Source;
use crate::reading::{Builder, JsonFile, Opened};
use std::path::Path;

/// The actual files that supply plugin identity, extension settings, and connector mappings.
pub(in crate::tools::codex) struct Manifest {
    /// The root manifest that identifies the plugin, or the sole compatibility manifest for the
    /// legacy format.
    pub identity: Opened,
    /// Whether the root manifest declares the portable Agent Plugins format.
    pub portable: bool,
    /// The compatibility manifest to use when the portable root manifest has no inline extension.
    overlay: Option<Opened>,
    /// Whether an inline extension is present. Even an empty object overrides the entire
    /// compatibility manifest.
    inline: bool,
    /// The local connector mapping file that `apps` points to.
    apps: Option<Opened>,
}

impl Manifest {
    /// Discovers the manifests and declared connector mappings. Files for disabled plugins remain
    /// available for viewing, but all are registered as having no effect.
    pub(super) fn read(root: &Path, enabled: bool, b: &mut Builder) -> Option<Self> {
        let root_file = root.join("plugin.json");
        let compatibility = root.join(".codex-plugin/plugin.json");
        let mut identity = None;
        match disk::look(&root_file) {
            Seen::Missing => {}
            Seen::File => {
                let id = b.file(&root_file);
                identity = b.open(&id).filter(|file| {
                    file.json()
                        .and_then(|f| f.node.get("$schema")?.as_str())
                        .is_some_and(|s| s.starts_with("https://agent-plugins.org/schemas/"))
                });
            }
            _ => return None,
        }
        let portable = identity.is_some();
        let identity = identity.or_else(|| legacy(root, b))?;
        let read = identity.json();
        let inline = portable
            && read
                .as_ref()
                .and_then(|read| read.node.get("extensions"))
                .and_then(|node| node.get("com.openai"))
                .is_some_and(|node| node.members().is_some());
        let overlay = if portable && paths::real_file(&compatibility).is_some() {
            b.idle(!enabled || inline);
            let id = b.file(&compatibility);
            b.idle(!enabled);
            (!inline).then(|| b.open(&id)).flatten()
        } else {
            None
        };
        let mut manifest = Self {
            identity,
            portable,
            overlay,
            inline,
            apps: None,
        };
        let apps_path = manifest
            .settings()
            .and_then(|read| read.node.get("apps"))
            .and_then(|node| node.as_str())
            .and_then(|name| super::inside(root, name));
        if let Some(path) = apps_path
            && paths::real_file(&path).is_some()
        {
            let id = b.file(&path);
            manifest.apps = b.open(&id);
        }
        Some(manifest)
    }

    /// Components can load only if both the plugin identity and the selected extension are
    /// readable.
    pub(super) fn valid(&self) -> bool {
        let Some(read) = self.json() else {
            return false;
        };
        let data = manifest_data(read);
        if !self.portable {
            return legacy_fields(&data);
        }
        if !fits(&data, &PORTABLE, &mut vec![]) {
            return false;
        }
        let name = data["name"].as_str().unwrap_or_default();
        if name.len() > 64
            || name.contains("--")
            || name.contains("..")
            || name.starts_with(['.', '-'])
            || name.ends_with(['.', '-'])
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".-".contains(&c))
        {
            return false;
        }
        if self.inline {
            return legacy_fields(&data["extensions"]["com.openai"]);
        }
        self.overlay.as_ref().is_none_or(|file| {
            file.json()
                .is_some_and(|read| legacy_fields(&manifest_data(read)))
        })
    }

    /// The original identity manifest, which supplies the description and version.
    pub(super) fn json(&self) -> Option<JsonFile<'_>> {
        self.identity.json()
    }

    /// The OpenAI extension settings and their actual source. The compatibility manifest can't
    /// override identity fields in the portable manifest.
    pub(in crate::tools::codex) fn settings(&self) -> Option<JsonFile<'_>> {
        if self.inline {
            let mut read = self.identity.json()?;
            read.node = read.node.get("extensions")?.get("com.openai")?;
            Some(read)
        } else if self.portable {
            self.overlay.as_ref()?.json()
        } else {
            self.identity.json()
        }
    }

    /// Settings that can declare hooks. Portable plugins must declare hooks in the root manifest's
    /// own OpenAI extension. Declarations in the compatibility manifest have no effect (Codex
    /// 0.180.0, `plugin-materialization/src/agent_plugin_manifest.rs`).
    pub(in crate::tools::codex) fn hook_settings(&self) -> Option<JsonFile<'_>> {
        if self.portable && !self.inline {
            None
        } else {
            self.settings()
        }
    }

    /// The path to the extension settings within the original file, used to identify the source of
    /// inline hooks.
    pub(in crate::tools::codex) fn settings_path(&self) -> Vec<Step> {
        if self.inline {
            vec![
                Step::Name("extensions".to_owned()),
                Step::Name("com.openai".to_owned()),
            ]
        } else {
            Vec::new()
        }
    }

    /// All manifest fields that don't already appear at the top of the detail view. The external
    /// mapping for `apps` replaces the path summary and retains the mapping file as its source.
    pub(super) fn fields(&self) -> Vec<Field> {
        let skip = [
            "$schema",
            "name",
            "description",
            "version",
            "skills",
            "mcpServers",
            "hooks",
            "extensions",
        ];
        let mut fields = self
            .json()
            .map(|read| read.fields(read.node, &skip))
            .unwrap_or_default();
        if self.portable
            && let Some(read) = self.settings()
        {
            fields.extend(read.fields(read.node, &skip));
        }
        if let Some(read) = self.apps.as_ref().and_then(Opened::json) {
            fields.retain(|field| field.name != "apps");
            fields.push(Field {
                ignored: None,
                name: "apps".to_owned(),
                value: read.value(read.node.get("apps").unwrap_or(read.node)),
            });
        }
        fields
    }
}

/// Continues looking for a compatibility manifest if the root manifest is unrelated. Stops at a
/// symbolic link or any other nonregular file.
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/utils/plugins/src/plugin_namespace.rs>
fn legacy(root: &Path, b: &mut Builder) -> Option<Opened> {
    for dir in [".codex-plugin", ".claude-plugin", ".cursor-plugin"] {
        let dir = root.join(dir);
        match disk::look(&dir) {
            Seen::Missing => continue,
            Seen::Dir => {}
            _ => return None,
        }
        let path = dir.join("plugin.json");
        match disk::look(&path) {
            Seen::Missing => continue,
            Seen::File => {
                let id = b.file(&path);
                return b.open(&id);
            }
            _ => return None,
        }
    }
    None
}

/// The legacy format checks types only for the manifest's own fields. Codex ignores errors in
/// component paths and default prompts.
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/plugin-materialization/src/manifest.rs#L50-L116>
fn legacy_fields(data: &serde_json::Value) -> bool {
    const TEXT: Shape = Shape::Nullable(&Shape::Text);
    const INTERFACE: Shape = Shape::Object(
        &[
            field("displayName", TEXT),
            field("shortDescription", TEXT),
            field("longDescription", TEXT),
            field("developerName", TEXT),
            field("category", TEXT),
            field("brandColor", TEXT),
            field("websiteUrl", TEXT),
            field("websiteURL", TEXT),
            field("privacyPolicyUrl", TEXT),
            field("privacyPolicyURL", TEXT),
            field("termsOfServiceUrl", TEXT),
            field("termsOfServiceURL", TEXT),
            field("composerIcon", TEXT),
            field("logo", TEXT),
            field("logoDark", TEXT),
            field("screenshots", STRINGS),
            field("capabilities", STRINGS),
        ],
        Others::Ignored,
    );
    const LEGACY: Shape = Shape::Object(
        &[
            field("name", Shape::Text),
            field("description", TEXT),
            field("version", TEXT),
            field("apps", TEXT),
            field("keywords", STRINGS),
            field("interface", Shape::Nullable(&INTERFACE)),
        ],
        Others::Ignored,
    );
    fits(data, &LEGACY, &mut vec![])
        && ["website", "privacyPolicy", "termsOfService"]
            .into_iter()
            .all(|key| {
                let ui = &data["interface"];
                ui.get(format!("{key}Url")).is_none() || ui.get(format!("{key}URL")).is_none()
            })
}

const STRINGS: Shape = Shape::List(&Shape::Text, 0);
const AUTHOR: Shape = Shape::Object(
    &[
        field("name", Shape::Text),
        field("email", Shape::Text),
        field("url", Shape::Text),
    ],
    Others::Refused,
);
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/plugin-materialization/src/agent_plugin_manifest.rs>
const PORTABLE: Shape = Shape::Object(
    &[
        required(
            "$schema",
            Shape::Word(&["https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"]),
        ),
        required("name", Shape::Filled),
        field("keywords", STRINGS),
        field("author", AUTHOR),
        field("version", Shape::Text),
        field("description", Shape::Text),
        field("homepage", Shape::Text),
        field("repository", Shape::Text),
        field("license", Shape::Text),
    ],
    Others::Ignored,
);

/// Builds a value from the original file's fields for plugin manifest validation.
fn manifest_data(read: JsonFile) -> serde_json::Value {
    let read = std::rc::Rc::new(read);
    plain(&Value::read(&read, read.node, Source::Plugin))
}

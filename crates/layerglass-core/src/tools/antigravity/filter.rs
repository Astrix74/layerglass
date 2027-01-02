//! The manifest's `include_only` and `exclude` filters compare names literally and don't support
//! wildcards. See <https://antigravity.google/docs/customization-discovery/>.
use crate::sources::references::MAX_INCLUDES;
use serde_json::Value;
use std::path::Path;

/// A single filter.
#[derive(Default)]
pub(super) struct Filter {
    /// Allows only these items. No restriction applies if omitted.
    pub only: Option<Vec<String>>,
    exclude: Vec<String>,
}

impl Filter {
    /// Reads the filters in an object. Returns no result for a malformed filter because it can't be
    /// treated as unrestricted.
    pub(super) fn parse(value: &Value) -> Option<Self> {
        let names = |key: &str| -> Option<Option<Vec<String>>> {
            let Some(list) = value.get(key) else {
                return Some(None);
            };
            let list = list.as_array().filter(|list| list.len() <= MAX_INCLUDES)?;
            let names: Option<Vec<String>> = list
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect();
            names.map(Some)
        };
        Some(Self {
            only: names("include_only")?,
            exclude: names("exclude")?.unwrap_or_default(),
        })
    }

    /// Checks whether an item passes the filter. Its path relative to the containing directory is
    /// `local`. Skills and plugins use directories. Rules and agents can use files.
    pub(super) fn accepts(&self, local: &Path) -> bool {
        self.only
            .as_ref()
            .is_none_or(|only| only.iter().any(|name| matches(name, local)))
            && !self.excludes(local)
    }

    /// Checks whether the filter explicitly excludes this item.
    pub(super) fn excludes(&self, local: &Path) -> bool {
        self.exclude.iter().any(|name| matches(name, local))
    }
}

/// A name can be a directory name, a filename with or without `.md`, or a relative path.
fn matches(name: &str, local: &Path) -> bool {
    let name = Path::new(name.trim_end_matches('/'));
    let markdown = local.extension().is_some_and(|ext| ext == "md");
    name == local
        || local.file_name().is_some_and(|own| name == Path::new(own))
        || markdown
            && (name == local.with_extension("")
                || local.file_stem().is_some_and(|own| name == Path::new(own)))
}

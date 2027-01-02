//! Adding a project in the Codex app counts as using Codex in that project directory.
//!
//! The app stores the list under `local-projects` in `.codex-global-state.json` in the settings
//! directory. Each project has a `rootPaths` list. This format was observed on this Mac. The
//! official documentation doesn't describe the file. The file also holds app state such as window
//! positions and drafts. The reader extracts only project directories, ignores everything else, and
//! leaves the file out of "Source files".
//!
//! When listing projects, `project.rs` calls `folders`. The parser skips unrelated values such as
//! drafts as it streams the local file, retaining only root paths. It returns those paths only
//! after validating the entire JSON document and checking the file's identity after the read.

use std::{
    fmt,
    io::Read,
    path::{Path, PathBuf},
};

use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};

/// The Codex app's state file in the selected configuration directory.
pub(super) const STATE_FILE: &str = ".codex-global-state.json";

/// Extracts project roots from the local state file. A missing, protected, or malformed file
/// supplies no projects, nor does a file that changes during the read.
pub(super) fn folders(home: &Path) -> Vec<PathBuf> {
    crate::sources::text::read_stream(&home.join(STATE_FILE), read_folders).unwrap_or_default()
}

/// Reads the entire JSON document in order, collecting only strings from each project's `rootPaths`
/// under `local-projects` in file order. If a target field repeats in one object, the last
/// occurrence wins. Returns `None` on a syntax error or extra data after valid JSON.
fn read_folders(reader: impl Read) -> Option<Vec<PathBuf>> {
    let mut json = serde_json::Deserializer::from_reader(reader);
    let mut paths = Vec::new();
    ProjectPaths {
        part: Part::State,
        paths: &mut paths,
    }
    .deserialize(&mut json)
    .ok()?;
    json.end().ok()?;
    Some(paths)
}

/// Levels from the outer state object through the project map and individual projects to the path
/// array and its string entries.
#[derive(Clone, Copy)]
enum Part {
    /// The full desktop state, searched for the project map.
    State,
    /// A map from arbitrary project IDs to project details.
    Projects,
    Project,
    Roots,
    /// One value in the path array. Only strings count toward the result.
    Path,
}

/// Fields to look for in a state or project object. Other fields needn't stay in memory, however
/// large they are.
#[derive(Deserialize)]
#[serde(field_identifier)]
enum Field {
    #[serde(rename = "local-projects")]
    Projects,
    #[serde(rename = "rootPaths")]
    Roots,
    /// Other data such as window state, drafts, or additional project details.
    #[serde(other)]
    Other,
}

/// Appends paths found at the current level to a shared result in order. The result stays out of
/// the configuration snapshot until all checks finish.
struct ProjectPaths<'a> {
    part: Part,
    paths: &'a mut Vec<PathBuf>,
}

impl<'de> DeserializeSeed<'de> for ProjectPaths<'_> {
    /// Writes paths directly to the result, so parsing doesn't need to return a project object.
    type Value = ();

    /// Accepts any JSON type and skips unexpected types mixed into the project map or root path
    /// array.
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ProjectPaths<'_> {
    /// All levels share a single path list without constructing a return value for each node.
    type Value = ();

    /// Parse errors stay within the reader.
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a Codex desktop project record")
    }

    /// Consumes project IDs in order without storing the IDs themselves. If `local-projects`
    /// repeats in the state object or `rootPaths` repeats in a project object, removes the paths
    /// previously collected for that object before reading the latest value.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        if matches!(self.part, Part::Projects) {
            while map.next_key::<IgnoredAny>()?.is_some() {
                map.next_value_seed(ProjectPaths {
                    part: Part::Project,
                    paths: self.paths,
                })?;
            }
            return Ok(());
        }
        if !matches!(self.part, Part::State | Part::Project) {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            return Ok(());
        }
        let start = self.paths.len();
        while let Some(field) = map.next_key::<Field>()? {
            let part = match (self.part, field) {
                (Part::State, Field::Projects) => Part::Projects,
                (Part::Project, Field::Roots) => Part::Roots,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    continue;
                }
            };
            self.paths.truncate(start);
            map.next_value_seed(ProjectPaths {
                part,
                paths: self.paths,
            })?;
        }
        Ok(())
    }

    /// Processes the root path array one entry at a time. Consumes arrays elsewhere without adding
    /// anything to the project list.
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        if matches!(self.part, Part::Roots) {
            while seq
                .next_element_seed(ProjectPaths {
                    part: Part::Path,
                    paths: self.paths,
                })?
                .is_some()
            {}
        } else {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
        }
        Ok(())
    }

    /// Collects strings only from the root path array.
    fn visit_str<E>(self, value: &str) -> Result<(), E> {
        if matches!(self.part, Part::Path) {
            self.paths.push(PathBuf::from(value));
        }
        Ok(())
    }

    /// A boolean represents neither a project nor a path.
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    /// A negative integer represents neither a project nor a path.
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    /// A nonnegative integer represents neither a project nor a path.
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    /// A fractional number represents neither a project nor a path.
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    /// A null value represents neither a project nor a path.
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/codex/app_projects.rs"]
mod tests;

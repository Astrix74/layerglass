//! Detection, configuration, search and native documentation links share a built-in tool inventory
//! that requires no disk access. It also lists each tool's kinds and where to configure them. The
//! sidebar follows this order and uses the locations to suggest a file for each empty kind.
use crate::catalog::{fields::FieldTable, kinds::KindTable, settings::SettingsTable};
use crate::model::{Bilingual, ConfigDomain, KindId, KindInfo, ToolId};
use std::sync::LazyLock;

/// Selects the client whose version determines configuration rules on the first scan when a tool
/// has multiple installations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClientPreference {
    /// Preserves the registered discovery order.
    DiscoveryOrder,
    /// Prefers a native launch link with an explicit version.
    NativeVersion,
    /// Prefers a command-line client with version evidence. Uses the desktop bundle only if no
    /// standalone command is available.
    CliVersion,
}

/// A documentation page on the tool's official site with URLs for English and Simplified Chinese.
#[derive(Clone, Copy)]
pub(crate) struct DocsPage {
    pub en: &'static str,
    /// The Simplified Chinese page, or the English page if there's no official Chinese equivalent.
    pub zh: &'static str,
}

impl DocsPage {
    /// A page available in both languages.
    pub(crate) const fn new(en: &'static str, zh: &'static str) -> Self {
        Self { en, zh }
    }

    /// A page available only in English.
    pub(crate) const fn english(url: &'static str) -> Self {
        Self { en: url, zh: url }
    }
}

impl From<DocsPage> for Bilingual {
    /// Converts both language versions of the documentation page to report links.
    fn from(page: DocsPage) -> Self {
        Self {
            en: page.en.into(),
            zh: page.zh.into(),
        }
    }
}

/// A tool's catalogs of kind, setting and field descriptions in display order.
pub(crate) struct Texts {
    pub kinds: &'static LazyLock<KindTable>,
    pub settings: &'static [(ConfigDomain, &'static LazyLock<SettingsTable>)],
    pub fields: Option<&'static LazyLock<FieldTable>>,
}

/// A locally registered tool and its common installation locations. Desktop bundles use Info.plist
/// and command-line installations use a manifest.
pub struct ToolInfo {
    pub(crate) texts: Option<&'static Texts>,
    /// A stable ID used only by the typed interface. Published IDs must never be reused.
    pub code: u32,
    /// The persisted name compatible with older preferences.
    pub key: &'static str,
    pub(crate) aliases: &'static [&'static str],
    /// The page describing which files the tool reads and where they live. The documentation button
    /// on the source files page opens it.
    pub(crate) docs: DocsPage,
    pub name: &'static str,
    /// A directory unique to this tool. The shared .agents directory can't establish the presence
    /// of any one tool.
    pub root: &'static str,
    /// Project configuration unique to the tool. Accepts only relative filenames registered at
    /// compile time.
    pub(crate) project_files: &'static [&'static str],
    /// macOS app bundle names without extensions.
    pub desktop: &'static [&'static str],
    /// Other products can share the app name, so a known bundle ID must match exactly.
    pub(crate) bundle_id: Option<&'static str>,
    /// Default priority until the user selects a client.
    pub(crate) client_preference: ClientPreference,
    /// Homebrew installation names.
    pub brew: &'static [&'static str],
    pub npm: &'static [&'static str],
    /// Identifies known installation entry points. A lone binary doesn't establish a version.
    pub command: &'static str,
    /// Additional command paths outside the default locations, relative to the home directory. The
    /// installation target still requires verification.
    pub(crate) extra_bins: &'static [&'static str],
    /// Homebrew installation names that identify desktop clients and must never count as CLI
    /// installations.
    pub(crate) desktop_brew: &'static [&'static str],
    /// The manifest inside the desktop app bundle's `Contents` directory that records the bundled
    /// CLI version.
    pub(crate) desktop_cli: Option<&'static str>,
    /// An environment variable that specifies a separate configuration file, used to check whether
    /// configuration exists.
    pub(crate) config_env: Option<&'static str>,
    /// Tool-specific entry points to watch in manually registered directories.
    pub(crate) folder_markers: &'static [&'static str],
    /// The most common locations for each kind in sidebar order. Kinds supplied only by plugins
    /// have no location.
    pub(crate) places: &'static [Place],
}

impl ToolId {
    /// Lists all kinds registered for this tool in sidebar order.
    pub fn kind_infos(self) -> &'static [KindInfo] {
        self.descriptor()
            .and_then(|info| info.texts)
            .map_or(&[], |texts| &texts.kinds.rows)
    }
}

/// The most common location for a kind.
pub(crate) struct Place {
    pub kind: KindId,
    /// The path for user configuration relative to the configuration directory. Paths starting with
    /// `~/` lie outside that directory. `<global>` stands for this setup's global configuration
    /// file.
    pub personal: &'static str,
    /// The path for project configuration relative to the project directory, or `None` if the tool
    /// doesn't read this kind from projects.
    pub project: Option<&'static str>,
    /// The key in the file that holds the content. The value is `None` when the whole file is one
    /// item.
    pub key: Option<&'static str>,
}

impl Place {
    /// A file that represents one item or belongs entirely to this kind.
    pub(crate) const fn file(
        kind: KindId,
        personal: &'static str,
        project: Option<&'static str>,
    ) -> Self {
        Self {
            kind,
            personal,
            project,
            key: None,
        }
    }

    /// Content stored under a key in a configuration file.
    pub(crate) const fn key(
        kind: KindId,
        key: &'static str,
        personal: &'static str,
        project: Option<&'static str>,
    ) -> Self {
        Self {
            kind,
            personal,
            project,
            key: Some(key),
        }
    }
}

/// A location for the interface. `<name>` stands for a user-defined name, and the interface
/// localizes the placeholder. `<global>` stands for this setup's global configuration file, which
/// moves with the configuration directory. The interface substitutes `Setup.global` for it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct KindPlace {
    /// A path relative to the configuration or project directory, or to the home directory if it
    /// starts with `~/`.
    pub path: String,
    /// The key in the file that holds the content. Without a key, the entire file is one item.
    pub key: Option<String>,
}

/// Returns the registered location for this kind, or `None` if the tool or the location for the
/// requested scope isn't registered.
pub fn kind_place(tool: ToolId, kind: KindId, in_project: bool) -> Option<KindPlace> {
    let place = tool.descriptor()?.places.iter().find(|p| p.kind == kind)?;
    let path = if in_project {
        place.project?
    } else {
        place.personal
    };
    Some(KindPlace {
        path: path.to_owned(),
        key: place.key.map(str::to_owned),
    })
}

/// A location checked to determine whether a tool is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CheckedPlace {
    Folder {
        /// A path starting with `~/`.
        path: String,
    },
    /// A command-line program to look for in common command directories.
    Command {
        name: String,
    },
    Application {
        name: String,
    },
    Homebrew {
        name: String,
    },
    Npm {
        name: String,
    },
}

/// Lists the locations checked for a tool, starting with the configuration directory and then
/// covering each installation method.
pub fn checked_places(tool: ToolId) -> Vec<CheckedPlace> {
    let Some(info) = tool.descriptor() else {
        return vec![];
    };
    let own = |names: &[&str], place: fn(String) -> CheckedPlace| -> Vec<CheckedPlace> {
        names.iter().map(|name| place((*name).to_owned())).collect()
    };
    let mut places = own(&[&format!("~/{}", info.root)], |path| {
        CheckedPlace::Folder { path }
    });
    places.extend(own(&[info.command], |name| CheckedPlace::Command { name }));
    places.extend(own(info.desktop, |name| CheckedPlace::Application { name }));
    places.extend(own(info.brew, |name| CheckedPlace::Homebrew { name }));
    places.extend(own(info.npm, |name| CheckedPlace::Npm { name }));
    places
}

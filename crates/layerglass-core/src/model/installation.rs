//! Where a tool is installed and which clients are present. `scan/installations.rs` gathers
//! evidence from installation records and common locations without running any programs. Tool
//! readers use the version to select applicable rules. Overview uses this information to show
//! clients.

/// An actual installation target. Commands bundled in a desktop app share its target. Standalone
/// installations each have their own ID.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ToolClient {
    /// An ID for selection only. Update operations don't accept it.
    pub id: String,
    /// The installation channel, such as a native package, standalone CLI, or package manager.
    pub channel: String,
    /// Client type is independent of distribution channel. A desktop cask doesn't read
    /// terminal-only settings.
    pub desktop: bool,
    /// The verified short version number.
    pub version: Option<String>,
    /// The version of the CLI bundled with the desktop app, independent of the app's own version.
    pub cli_version: Option<String>,
    /// The command points to the same app bundle.
    pub linked_command: bool,
    /// Distinguishes installations from the same channel. Can't be used to open files for reading.
    pub location: String,
}

/// A tool's installation source and verifiable version. A product may have multiple clients
/// installed. The version applies only to the specified channel.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ToolInstallation {
    pub clients: Vec<ToolClient>,
    pub name: String,
    /// An executable or installation manifest provides evidence of installation.
    pub installed: bool,
    /// The version verified at the installation location. Absent if it can't be verified.
    pub version: Option<String>,
    /// Checks only for a dedicated directory without reading any configuration contents.
    pub has_configuration: bool,
    /// The directory the user selected in the folder picker contains an entry unique to this tool.
    /// Access to that directory alone doesn't establish that the tool is installed locally.
    pub project_configuration: bool,
    /// Checks were restricted, so missing information doesn't establish that the tool is absent.
    pub restricted: bool,
    /// The installation channel that supplied the evidence. Doesn't indicate what PATH or the
    /// terminal selects at runtime.
    pub channel: Option<String>,
}

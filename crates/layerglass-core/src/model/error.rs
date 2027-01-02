//! Errors the core returns when it can't fulfill the app interface's request for a file or secret
//! by ID. The interface uses the code from `Error::code` to display a message in the user's
//! language. The English sentence in `#[error(...)]` supplies extra detail. The app interface
//! passes both to the UI.

/// Why opening a file or revealing a secret by ID failed. `thiserror` generates the English
/// description (`Display`) from each variant's `#[error(...)]`, filling placeholders such as `{0}`
/// and `{file}` with values from the variant.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file ID isn't in this scan's report. For example, the interface may still have an ID
    /// from the previous scan. The variant holds that ID.
    #[error("unknown file id `{0}`; read the configuration again")]
    UnknownFile(String),
    /// The file has no secret at this index.
    #[error("file `{file}` has no secret number {index}")]
    UnknownSecret {
        file: String,
        /// The secret index supplied by the interface, counting from 0.
        index: u32,
    },
    /// On reread, the file can no longer be treated as text because it's too large, binary, a
    /// credentials file, or unreadable.
    #[error("cannot read {path} as text")]
    NotText { path: String },
    /// The directory lacks read permission, is offline, or is otherwise inaccessible. The path
    /// identifies the affected resources.
    #[error("cannot read component folder {path}")]
    DirectoryUnavailable {
        /// The redacted directory path.
        path: String,
    },
    /// The file changed after the user opened it. The secret stays hidden because the same index
    /// could now refer to a different value.
    #[error("{path} changed since it was opened")]
    FileChanged { path: String },
}

impl Error {
    /// Returns the stable error kind name the interface uses to look up a translation. The
    /// `&'static str` is built into the program, stays valid throughout its lifetime, and requires
    /// no extra allocation.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownFile(_) => "unknownFile",
            Self::UnknownSecret { .. } => "unknownSecret",
            Self::NotText { .. } => "notText",
            Self::DirectoryUnavailable { .. } => "directoryUnavailable",
            Self::FileChanged { .. } => "fileChanged",
        }
    }
}

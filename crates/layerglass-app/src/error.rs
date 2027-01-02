//! Tells Swift why an app API operation failed. Swift uses the variant to display a localized
//! message and its values to supply details. The English text in `#[error(...)]` is for developers,
//! for example when a test fails. The UI never displays it. Each core error
//! (`layerglass_core::Error`) from opening a file by ID or revealing a secret maps to a
//! corresponding variant here.

/// The reason an operation failed. `thiserror` generates English descriptions from each variant's
/// `#[error(...)]`. With `uniffi::Error`, Swift can `catch` the error with its variant and values
/// intact.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum LayerglassError {
    /// Layerglass can't find the current user's home folder to read the configuration.
    #[error("no home folder")]
    NoHome,
    /// The operation has no usable scan or session. This can happen before the first scan, after
    /// the window closes, or when a request refers to an outdated selection.
    #[error("the configuration hasn't been read yet")]
    NotScanned,
    /// The latest scan has no file with this ID. The UI may still have an older ID.
    #[error("unknown file id `{file}`; read the configuration again")]
    UnknownFile { file: String },
    /// The file has no secret at this index.
    #[error("file `{file}` has no secret number {index}")]
    UnknownSecret {
        file: String,
        /// The secret index supplied by the UI, starting at 0.
        index: u32,
    },
    /// On reread, the file no longer qualifies as text. It's too large, binary, a credentials file,
    /// or unreadable.
    #[error("cannot read {path} as text")]
    NotText {
        /// The display path, such as `~/.claude/settings.json`.
        path: String,
    },
    /// The current directory lacks read permission, is offline, or is otherwise inaccessible. The
    /// path identifies the affected resources.
    #[error("cannot read component folder {path}")]
    DirectoryUnavailable {
        /// The directory path with sensitive information removed.
        path: String,
    },
    /// The file changed after the user opened it. Layerglass won't reveal the secret because the
    /// same index could now refer to a different value.
    #[error("{path} changed since it was opened")]
    FileChanged { path: String },
    /// The selected folder contains no configuration for any tool, so it can't be added as a setup.
    #[error("no tool's settings in that folder")]
    NotToolFolder,
    /// The report has no manually added folder with this registration ID.
    #[error("not an added folder: {registration}")]
    NotAddedFolder { registration: String },
    /// The displayed setup has no such project. The UI may still hold an older ID or may have
    /// switched setups.
    #[error("unknown project `{project}`; read the configuration again")]
    UnknownProject { project: String },
    /// The original record was deleted or a different session now occupies the same location.
    #[error("this session is no longer on disk")]
    SessionGone,
    /// The main database or write-ahead log changed during copying, or the copy still won't open
    /// after retries.
    #[error("session database is busy")]
    SessionDatabaseBusy,
    /// Copy-on-write is unavailable and a full copy exceeds the size limit.
    #[error("session database exceeds the 1 GB full-copy limit")]
    SessionDatabaseTooLarge,
    /// The records are corrupt or the database schema is unsupported.
    #[error("unrecognized session records")]
    SessionRecordsUnreadable,
    /// The system couldn't create or copy a temporary file. Preserves the reason the system gave.
    #[error("cannot copy session database: {detail}")]
    SessionCopyFailed { detail: String },
    /// Layerglass couldn't write its list of manually added folders or its preferences to the app
    /// data folder.
    #[error("cannot save to the app data folder: {detail}")]
    CantSave {
        /// The system's reason in English. The UI appends it verbatim to the message.
        detail: String,
    },
}

impl From<layerglass_core::Error> for LayerglassError {
    /// Maps each core error to the variant of the same name and preserves its values.
    fn from(error: layerglass_core::Error) -> Self {
        match error {
            layerglass_core::Error::UnknownFile(file) => Self::UnknownFile { file },
            layerglass_core::Error::UnknownSecret { file, index } => {
                Self::UnknownSecret { file, index }
            }
            layerglass_core::Error::NotText { path } => Self::NotText { path },
            layerglass_core::Error::DirectoryUnavailable { path } => {
                Self::DirectoryUnavailable { path }
            }
            layerglass_core::Error::FileChanged { path } => Self::FileChanged { path },
        }
    }
}

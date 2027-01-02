//! Types the interface needs when asking a tool to run a task.

/// Why a task didn't finish. The interface provides an explanation for each reason.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FailureReason {
    /// The user hasn't signed in to the tool or the sign-in has expired.
    SignedOut,
    /// The quota is exhausted or requests are too frequent.
    LimitReached,
    /// The command-line program couldn't be found.
    NotFound,
    TimedOut,
    /// The response doesn't match the required format.
    Unreadable,
    /// The tool confirmed that the suggestion no longer applies or made no changes to any file.
    NothingToChange,
    /// The user stopped the task.
    Cancelled,
    /// The app quit while the task was running.
    Interrupted,
    /// Another error, with the tool's own explanation.
    Other,
    /// The tool couldn't connect to the network or the model service.
    Offline,
}

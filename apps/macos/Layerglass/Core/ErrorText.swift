// Converts each `LayerglassError` category and its accompanying context into interface text. Callers use it to report
// failed reads, writes, and version checks.

import Foundation

extension LayerglassError {
    var sentence: String {
        switch self {
        case .NoHome: String(localized: "No home folder found")
        case .NotScanned: String(localized: "The configuration hasn't been read yet")
        case .UnknownFile: String(localized: "This file isn't in the last read")
        case .UnknownSecret: String(localized: "That value is no longer in the file")
        case .DirectoryUnavailable(let path): String(localized: "Can’t read folder \(path). Check its permissions and volume availability.")
        case .NotText(let path): String(localized: "\(path) can't be read as text now")
        case .FileChanged(let path): String(localized: "\(path) changed since you opened it; open it again")
        case .NotToolFolder: String(localized: "No tool's settings in that folder")
        case .NotAddedFolder: String(localized: "That setup is no longer there")
        case .UnknownProject: String(localized: "This project isn't in the setups on screen")
        case .SessionGone: String(localized: "This session is no longer on disk.")
        case .SessionDatabaseBusy: String(localized: "The tool is writing to its session database. Try again in a moment.")
        case .SessionDatabaseTooLarge:
            String(
                localized:
                    "This session database is larger than 1 GB. Layerglass can only read it if both data folders are on the same disk and the disk supports fast copying."
            )
        case .SessionRecordsUnreadable:
            String(localized: "Layerglass couldn’t read the session records. They may be incomplete or from a newer version of the tool.")
        case .SessionCopyFailed(let detail): String(localized: "Layerglass couldn’t copy the session database: \(detail)")
        case .CantSave(let detail): String(localized: "Layerglass couldn't save to its own data folder: \(detail)")
        }
    }
}

/// Returns the message to show when an operation fails. Uses the core's own message for core errors and a generic one
/// for unexpected errors.
func errorSentence(_ error: any Error) -> String {
    (error as? LayerglassError)?.sentence ?? String(localized: "Something went wrong")
}

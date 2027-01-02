import Foundation
import Testing

@testable import Layerglass

struct SessionErrorTests {
    @Test func aBusyDatabaseCanBeRetried() {
        #expect(
            errorSentence(LayerglassError.SessionDatabaseBusy)
                == String(localized: "The tool is writing to its session database. Try again in a moment."))
    }

    @Test func aLargeDatabaseExplainsTheCopyRequirements() {
        #expect(
            errorSentence(LayerglassError.SessionDatabaseTooLarge)
                == String(
                    localized:
                        "This session database is larger than 1 GB. Layerglass can only read it if both data folders are on the same disk and the disk supports fast copying."
                ))
    }

    @Test func anUnreadableRecordIsDifferentFromACopyFailure() {
        #expect(
            errorSentence(LayerglassError.SessionRecordsUnreadable)
                == String(
                    localized: "Layerglass couldn’t read the session records. They may be incomplete or from a newer version of the tool."))
        let detail = "No space left on device"
        #expect(
            errorSentence(LayerglassError.SessionCopyFailed(detail: detail))
                == String(localized: "Layerglass couldn’t copy the session database: \(detail)"))
    }
}

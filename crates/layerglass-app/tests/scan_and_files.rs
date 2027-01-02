//! Opens files by ID and searches their contents through a retained snapshot. Checks that a secret
//! index can reveal the original value only for the version the user is viewing.

mod test_mac;

use layerglass_app::LayerglassError;
use layerglass_core::model::Report;
use test_mac::Mac;

/// Looks up a file by display path in the report and returns its ID.
fn file_id(report: &Report, path: &str) -> String {
    report
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} is in the report"))
        .id
        .clone()
}

#[path = "scan_and_files/files.rs"]
mod files;
#[path = "scan_and_files/preview.rs"]
mod preview;
#[path = "scan_and_files/scan.rs"]
mod scan;

//! Claude Code 2.1.340 limits on front matter in project and plugin files. See
//! <https://code.claude.com/docs/en/changelog>.
use crate::format::markdown;
use crate::model::{DefinitionDiagnostic, DiagnosticReason, Source};
use crate::reading::Builder;

/// The official documentation specifies only 64 KB. Counts raw bytes between the delimiter lines so
/// masking can't change the measured length.
pub(super) fn diagnostic(b: &Builder, file: &str, source: Source) -> Option<DefinitionDiagnostic> {
    const LIMIT: usize = 64 * 1024;
    if !matches!(source, Source::Project | Source::Plugin) {
        return None;
    }
    let range = markdown::header_range(b.loaded(file)?.text())?;
    (range.len() > LIMIT)
        .then(|| DefinitionDiagnostic::new(file.to_owned(), DiagnosticReason::HeaderTooLarge, None))
}

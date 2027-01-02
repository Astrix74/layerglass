//! Cross-session messaging has no file of its own. Its only key, `crossSessionInbound`, lives in
//! settings files, so this tab lists the settings rows that define it.
//!
//! After reading settings, `setup` in `tools/claude/mod.rs` calls `kind` to copy those rows from
//! the settings kind. The result goes in `Setup.kinds` between dynamic workflows and hooks. When
//! reading a project, `project/kinds.rs` does the same for the project's own settings.
//!
//! See "Control inbound messages" in <https://code.claude.com/docs/en/cross-session-messaging>.

use crate::model::ids;
use crate::model::{Detail, Item, Kind, KindId};

/// The only key for this kind (see "Control inbound messages" in cross-session-messaging).
const KEY: &str = "crossSessionInbound";

/// Selects rows that define `crossSessionInbound` from the previously read settings kind `settings`
/// and returns the cross-session messaging kind.
///
/// Gives each row a separate ID because it belongs to the tab where the user opens it. The same row
/// has a different ID on the settings tab. Both kinds share `unread` so this tab also reports
/// malformed settings files it can't read.
pub(crate) fn kind(settings: &Kind) -> Kind {
    let items = settings
        .items
        .iter()
        .filter(|item| matches!(&item.detail, Detail::Setting(s) if s.key == KEY))
        // Reuse the settings content and generate a separate item ID for this kind.
        .map(|item| Item {
            id: ids::id('i', &["messaging", &item.id]),
            ..item.clone()
        })
        .collect();
    Kind {
        id: KindId::Messaging,
        files: Vec::new(),
        items,
        unread: settings.unread.clone(),
    }
}

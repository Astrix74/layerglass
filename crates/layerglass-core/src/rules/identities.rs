//! Groups sources by object identity in a read-only snapshot. Each entry point records separately
//! whether it takes effect for diagnostics and navigation.
use std::collections::BTreeMap;

/// One path to the same physical file. The file ID is valid only in the caller's snapshot.
pub struct Entry<'a> {
    /// The object identity confirmed by the scan.
    pub identity: &'a str,
    pub tool: u32,
    pub file: &'a str,
    /// Whether there's evidence of use in the selected configuration and its projects.
    pub selected: bool,
}

/// Keeps only objects discovered by at least two tools. Duplicate paths don't increase the tool
/// count.
pub fn shared<'a>(
    entries: impl IntoIterator<Item = Entry<'a>>,
) -> BTreeMap<&'a str, Vec<Entry<'a>>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for entry in entries {
        groups.entry(entry.identity).or_default().push(entry);
    }
    groups.retain(|_, items| {
        items.sort_by_key(|e| (e.tool, e.file));
        items.dedup_by_key(|e| (e.tool, e.file));
        items.first().map(|e| e.tool) != items.last().map(|e| e.tool)
    });
    groups
}

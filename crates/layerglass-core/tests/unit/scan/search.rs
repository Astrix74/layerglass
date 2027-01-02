//! Limits the memory a snapshot retains over time. Avoids double counting skipped, changed, or
//! large files and concurrent rereads.
use super::*;

fn text(size: usize) -> Arc<Indexed> {
    Arc::new(Indexed::Text(Text {
        shown: String::with_capacity(size),
        lower: String::with_capacity(size),
        stamp: None,
    }))
}

#[test]
fn cached_bytes_include_both_buffers_and_expire_with_the_revision() {
    let mut cache = Cache::default();
    let first = text(MAX_CACHED_BYTES / 2);
    cache.remember("one", &first);
    cache.remember("one", &first);
    assert_eq!(cache.bytes, MAX_CACHED_BYTES);
    cache.remember("two", &text(8));
    assert_eq!(cache.entries.len(), 1);
    cache.remember("one", &Arc::new(Indexed::Changed));
    cache.remember("huge", &text(MAX_CACHED_BYTES / 2 + 1));
    cache.remember("skip", &Arc::new(Indexed::Skip));
    assert_eq!(cache.bytes, 0);
    assert!(cache.entries.is_empty());
}

#[test]
fn empty_sources_cannot_grow_the_index_without_limit() {
    let mut cache = Cache::default();
    let empty = text(0);
    for i in 0..=MAX_CACHED_FILES {
        cache.remember(&i.to_string(), &empty);
    }
    assert_eq!(cache.entries.len(), MAX_CACHED_FILES);
}

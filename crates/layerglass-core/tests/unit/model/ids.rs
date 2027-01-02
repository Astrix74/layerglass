use super::id;

#[test]
fn same_parts_same_id_and_parts_do_not_run_together() {
    assert_eq!(id('f', &["/a/b"]), id('f', &["/a/b"]));
    assert_ne!(id('f', &["ab", "c"]), id('f', &["a", "bc"]));
    assert_ne!(id('f', &["/a"]), id('i', &["/a"]));
}

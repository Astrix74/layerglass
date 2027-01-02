use super::*;

#[test]
fn values_and_last_key_lines_come_from_the_same_json5_tree() {
    let raw = "{a:1, /*\nx*/\na: [0x10, -0x10, +.5, 1.e2, Infinity, -NaN],}";
    let doc = settings(Lang::Json5, raw).unwrap();
    let At::Path(path) = doc.at(&["a"]) else {
        panic!()
    };
    let member = doc.root.member_at(&path).unwrap();
    assert_eq!(json::LineIndex::new(raw).line(member.name_at.start), 3);
    assert_eq!(
        doc.at(&["a", "0"]),
        At::Path(vec![Step::Name("a".into()), Step::Place(0)])
    );
    assert_eq!(doc.at(&["a", "6"]), At::File);
    assert_eq!(
        doc.data,
        serde_json::json!({"a":[16,-16,0.5,100.0,null,null]})
    );
}

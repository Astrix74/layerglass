use super::*;

#[test]
fn reads_the_name_description_and_phase_titles() {
    let text = r#"
// A comment with export const nothing
export const meta = {
  name: 'review-changes',
  description: "Review what's changed, 'carefully'",
  phases: [{ title: 'Review', detail: 'read' }, { title: `Verify` }],
}
const name = 'not this';
"#;
    assert_eq!(
        read(text),
        Meta {
            name: Some("review-changes".into()),
            description: Some("Review what's changed, 'carefully'".into()),
            phases: vec!["Review".into(), "Verify".into()],
        }
    );
}

#[test]
fn nested_fields_of_the_same_name_dont_count() {
    let meta = read("export const meta = { extra: { name: 'inner' }, name: 'outer' }");
    assert_eq!(meta.name.as_deref(), Some("outer"));
}

#[test]
fn no_block_means_nothing_and_a_broken_one_keeps_what_it_read() {
    assert_eq!(read("const x = 1"), Meta::default());
    let meta = read("export const meta = { name: 'a', description: 'unfinished");
    assert_eq!(meta.name.as_deref(), Some("a"));
}

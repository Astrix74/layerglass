use crate::{NoPreferences, machine::Machine, reading::Builder};
use std::sync::Arc;

#[test]
fn missing_original_rows_mark_the_file_unresolved_instead_of_inventing_a_winner() {
    let machine = Machine::new();
    machine.file("config.toml", b"model = 'example'\n");
    let mut builder = Builder::new(&machine.roots, Arc::new(NoPreferences));
    let files = super::super::files(&machine.roots, &machine.roots.home, &mut builder);
    let settings = files.evaluate(None, None).settings(&[]);
    assert_eq!(settings.unresolved, [files.user.unwrap()]);
    assert_eq!(settings.count, 0);
    assert!(settings.merged.is_empty());
}

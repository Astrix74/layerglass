#![allow(clippy::disallowed_methods)]

use crate::{
    machine::Machine,
    sources::{Discovery, Format, Inventory, MAX_DEPTH},
};
use std::path::PathBuf;

pub(super) fn verify(
    missing_is_incomplete: bool,
    expand: impl Fn(&mut Discovery<'_>, &str) -> Vec<PathBuf>,
) {
    let machine = Machine::new();
    let root = &machine.roots.home;
    let dir = root.join("docs");
    let boundary = dir.join("sub/".repeat(MAX_DEPTH));
    std::fs::create_dir_all(boundary.join("deeper")).unwrap();
    for file in [
        dir.join("one.md"),
        dir.join("two.md"),
        boundary.join("last.md"),
        boundary.join("deeper/skipped.md"),
    ] {
        std::fs::write(file, "example").unwrap();
    }

    let run = |pattern: &str, budget| {
        let mut paths = vec![];
        let catalog = Inventory::collect(
            &machine.roots,
            None,
            None,
            None,
            &|_, _| Format::ByExtension,
            &mut Default::default(),
            |scan| {
                scan.remaining = budget;
                paths = expand(scan, pattern);
            },
        );
        paths.sort();
        (paths, catalog.incomplete)
    };
    let flat = vec![dir.join("one.md"), dir.join("two.md")];
    assert_eq!(run("docs/*.md", 3), (flat.clone(), false));
    assert_eq!(run("docs/*.md", 2), (vec![], true));
    let mut nested = flat;
    nested.push(boundary.join("last.md"));
    nested.sort();
    assert_eq!(run("docs/**/*.md", 100), (nested, true));
    assert_eq!(run("missing/*.md", 100), (vec![], missing_is_incomplete));
}

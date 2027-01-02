//! Sharing lookups between projects in one scan must preserve file versions, authorized scope, and
//! budgets.
#![allow(clippy::disallowed_methods)]
use super::*;
use crate::{
    machine::Machine,
    model::declaration::{Category, Scope},
    sources::{Discovery, Format, Inventory, TreeRules, extensions::HEADER_BYTES},
};
use std::fs;

struct Home(Machine);

impl Home {
    fn file(&self, path: &str, text: &str) -> PathBuf {
        fs::create_dir_all(self.0.roots.home.join(path).parent().unwrap()).unwrap();
        self.0.file(path, text.as_bytes())
    }

    fn collect(
        &self,
        observed: &mut Observed,
        project: Option<&Path>,
        collect: impl FnOnce(&mut Discovery<'_>),
    ) -> Inventory {
        let format = |_, _: &Path| Format::ByExtension;
        Inventory::collect(
            &self.0.roots,
            project,
            None,
            None,
            &format,
            observed,
            collect,
        )
    }
}

fn versions(inventory: &Inventory) -> Vec<(PathBuf, u64)> {
    let entries = inventory.registry.iter().flatten();
    entries
        .map(|entry| (entry.path.clone(), entry.stamp.size))
        .collect()
}

#[test]
fn projects_in_one_scan_see_the_same_version_and_the_next_scan_sees_the_new_one() {
    let home = Home(Machine::new());
    let first = home.file("agents/first.md", "---\nname: old\n---\n");
    let read = |observed: &mut Observed| {
        let mut heads = Vec::new();
        let inventory = home.collect(observed, None, |scan| {
            scan.tree("agents", Category::Agents, TreeRules::new(&[".md"]));
            for file in 0..scan.catalog.files.len() {
                heads.push(scan.opening(file).unwrap().0);
            }
        });
        assert!(!inventory.incomplete);
        (versions(&inventory), heads)
    };
    let mut observed = Observed::default();
    let before = read(&mut observed);
    fs::remove_file(first).unwrap();
    home.file("agents/first.md", "---\nname: replaced\n---\n");
    home.file("agents/second.md", "new");
    assert_eq!(read(&mut observed), before);
    let (files, heads) = read(&mut Observed::default());
    assert_eq!(files.len(), 2);
    assert!(heads[0].contains("replaced"));
}

#[test]
fn a_personal_file_already_seen_is_still_refused_to_a_project() {
    let home = Home(Machine::new());
    let personal = home.file("shared/notes.md", "text");
    let project = home.0.roots.home.join("work");
    fs::create_dir_all(&project).unwrap();
    let mut observed = Observed::default();
    let allowed = home.collect(&mut observed, None, |scan| {
        scan.fixed(personal.clone(), Category::Instructions, None);
    });
    assert!(allowed.registry[0].is_some());
    let refused = home.collect(&mut observed, Some(&project), |scan| {
        scan.scope = Scope::Project;
        scan.root = project.clone();
        scan.register(personal.clone(), Category::Instructions, None);
    });
    assert!(refused.registry[0].is_none());
    assert_eq!(
        refused.files[0].problem,
        Some(ReferenceProblem::OutsideScope)
    );
}

#[test]
fn a_project_short_of_budget_does_not_shorten_the_opening_for_the_next() {
    let home = Home(Machine::new());
    let file = home.file("notes.md", &"a".repeat(HEADER_BYTES * 2));
    let opening = |observed: &mut Observed, budget: u64| {
        let mut read = None;
        let inventory = home.collect(observed, None, |scan| {
            scan.budget = budget;
            scan.fixed(file.clone(), Category::Instructions, None);
            read = scan.opening(0).map(|(text, more)| (text.len(), more));
            assert_eq!(scan.budget, budget - read.map_or(0, |(n, _)| n as u64));
        });
        (read, inventory.incomplete)
    };
    let mut observed = Observed::default();
    let budgets = [0, 10, 1 << 20, 10, 0];
    for budget in budgets {
        assert_eq!(
            opening(&mut observed, budget),
            opening(&mut Observed::default(), budget),
            "{budget}"
        );
    }
    assert_eq!(
        opening(&mut observed, 1 << 20),
        (Some((HEADER_BYTES, true)), false)
    );
}

#[test]
fn a_directory_over_the_limit_is_reported_every_time() {
    let home = Home(Machine::new());
    for n in 0..=ENTRY_LIMIT {
        home.file(&format!("agents/{n}.txt"), "");
    }
    let mut observed = Observed::default();
    for _ in 0..2 {
        let inventory = home.collect(&mut observed, None, |scan| {
            scan.tree("agents", Category::Agents, TreeRules::new(&[".md"]));
            assert_eq!(scan.remaining, 0);
        });
        assert!(inventory.incomplete);
    }
}

//! Projects found in the database can be used directly to filter sessions and locate review
//! directories.
use crate::{copies::Copies, fixtures::Fixture};
use layerglass_core::{
    NoPreferences, change_matters, project_id, rules::project_rows, scan,
    scan_with_project_databases,
};
use std::sync::{Arc, atomic::Ordering};

pub(super) fn check(f: &Fixture, file: &str, expected: usize) {
    let plain = scan(&f.roots);
    assert!(project_rows(plain.report(), &[]).is_empty());
    assert!(!plain.installations().iter().any(|item| item.restricted));
    let copies = Arc::new(Copies::default());
    let snapshot = scan_with_project_databases(
        &f.roots,
        Arc::new(NoPreferences),
        None,
        &Default::default(),
        Some(copies.as_ref()),
        |_| {},
    );
    let rows = project_rows(snapshot.report(), &[]);
    assert_eq!(rows.len(), 1);
    let project = &rows[0];
    assert_eq!(project.id, project_id(&f.path("shop")));
    assert_eq!(copies.0.load(Ordering::Relaxed), 1);
    assert!(copies.1.lock().unwrap().iter().all(|p| !p.exists()));
    let paths = snapshot.watch_paths();
    for suffix in ["", "-wal", "-shm"] {
        assert!(!change_matters(&paths, &f.path(&format!("{file}{suffix}"))));
    }
    let setup = &project.tools[0].setup;
    assert_eq!(
        snapshot.project_folder(setup, &project.id),
        Some(f.path("shop"))
    );
    let (list, sessions) = snapshot
        .sessions(setup, Some(&project.id), copies, &|| false)
        .unwrap();
    assert_eq!(sessions.len(), expected);
    for row in sessions {
        let session = list.open(&row.id).unwrap();
        assert_eq!(
            session.matching_project(|id| id == project.id).as_ref(),
            Some(&project.id)
        );
    }
}

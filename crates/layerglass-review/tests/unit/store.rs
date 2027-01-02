#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, model::ToolId};
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};

fn scope() -> ReadScope {
    ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]))
}

#[test]
fn private_database_recovers_interrupted_review_and_rolls_back_failed_transaction() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("app");
    let db = Store::open(&dir).unwrap();
    let path = dir.join("improve.sqlite");
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
    let place = ReviewPlace {
        tool: ToolId::Codex,
        setup: "demo".into(),
        project: None,
    };
    let schedule = Schedule {
        hour: 10,
        weekday: Some(1),
    };
    db.write(|book, _| {
        book.schedules.insert(
            place.clone(),
            Timing {
                schedule,
                last: 73,
                through: 42,
                client: None,
            },
        );
        let run = ReviewRun {
            id: "r".into(),
            place: place.clone(),
            started: 1,
            sessions: vec![],
            automatic: false,
            window: None,
            state: RunState::Running { step: None },
        };
        book.runs.insert(
            run.id.clone(),
            Arc::new(History {
                run,
                window: None,
                visible: true,
                completion: None,
                suggestions: vec![],
                added: vec![],
                updated: vec![],
                coverage: Default::default(),
                retry_of: None,
            }),
        );
        Ok(())
    })
    .unwrap();
    let result = db.write(|book, tx| {
        book.schedules.clear();
        tx.execute("DELETE FROM reviews", [])?;
        Err::<(), _>(ReviewError::Unknown)
    });
    assert!(result.is_err());
    assert_eq!(db.read().schedules[&place].last, 73);
    assert_eq!(db.read().schedules[&place].through, 42);
    drop(db);
    let db = Store::open(&dir).unwrap();
    db.interrupt(0, |_, _| unreachable!()).unwrap();
    drop(db);
    let db = Store::open(&dir).unwrap();
    assert_eq!(db.read().schedules[&place].schedule, schedule);
    assert!(matches!(
        db.read().runs["r"].run.state,
        RunState::Failed {
            reason: FailureReason::Interrupted,
            ..
        }
    ));
}

#[test]
fn newer_corrupt_or_linked_database_is_not_overwritten() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join("improve.sqlite");
    let db = Store::open(dir).unwrap();
    db.with_connection(|conn| Ok(conn.pragma_update(None, "user_version", 999)?))
        .unwrap();
    drop(db);
    let bytes = fs::read(&path).unwrap();
    assert!(matches!(
        Store::open(dir),
        Err(ReviewError::DatabaseTooNew { version: 999 })
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, b"damaged database").unwrap();
    assert!(matches!(
        Store::open(dir),
        Err(ReviewError::DatabaseDamaged)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"damaged database");
    let other = dir.join("other");
    fs::rename(&path, &other).unwrap();
    symlink(&other, &path).unwrap();
    assert!(Store::open(dir).is_err());
    assert_eq!(fs::read(other).unwrap(), b"damaged database");
    assert!(Store::open(Path::new("/net/test")).is_err());
}

#[test]
fn reopening_waits_for_the_previous_owner_without_locking_preferences() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    let first = Store::open(path).unwrap();
    let prefs = fs::File::open(path).unwrap();
    prefs.try_lock().unwrap();
    let (send, rx) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        let next = s.spawn(move || {
            let _scope = scope();
            let store = Store::open(path);
            send.send(store.is_ok()).unwrap();
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(60))
                .is_err()
        );
        drop(first);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
        next.join().unwrap();
    });
}

#[test]
fn a_waiting_owner_sees_the_final_commit_of_the_previous_owner() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let first = Store::open(root).unwrap();
    let place = ReviewPlace {
        tool: ToolId::Codex,
        setup: "test".into(),
        project: None,
    };
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::scope(|threads| {
        let next = threads.spawn(|| {
            let _scope = scope();
            send.send(()).unwrap();
            let second = Store::open(root).unwrap();
            assert_eq!(second.read().schedules[&place].last, 73);
        });
        receive.recv().unwrap();
        first
            .write(|book, _| {
                book.schedules.insert(
                    place.clone(),
                    Timing {
                        client: None,
                        schedule: Schedule {
                            hour: 10,
                            weekday: None,
                        },
                        last: 73,
                        through: 42,
                    },
                );
                Ok(())
            })
            .unwrap();
        drop(first);
        next.join().unwrap();
    });
}

#[test]
fn new_databases_use_the_frozen_version_two_schema() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(
        include_str!("fixtures/v2.sql"),
        include_str!("../../src/store/schema.sql")
    );
    store
        .with_connection(|db| {
            let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            assert_eq!(version, 3);
            Ok(())
        })
        .unwrap();
}

#[test]
fn version_two_records_round_trip_without_losing_new_fields() {
    fn check<T: DeserializeOwned + Serialize>(value: &serde_json::Value) {
        let record: T = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&serde_json::to_value(record).unwrap(), value);
    }
    let sample: serde_json::Value = serde_json::from_str(include_str!("fixtures/v2.json")).unwrap();
    check::<History>(&sample["review"]);
    check::<Entry>(&sample["entry"]);
    check::<SuggestionStatus>(&sample["failure"]);
    check::<crate::model::ChangedFile>(&sample["difference"]);
    check::<ReviewPlace>(&sample["place"]);
    check::<Schedule>(&sample["schedule"]);
}

#[test]
fn both_versions_of_the_second_database_persist_the_first_draft() {
    let _scope = scope();
    for revised in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open(dir.path().join("improve.sqlite")).unwrap();
        db.execute_batch(include_str!("fixtures/v2.sql")).unwrap();
        db.pragma_update(None, "user_version", 2).unwrap();
        let mut sample: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/v2.json")).unwrap();
        let entry = &mut sample["entry"];
        if revised {
            entry["revised"] = serde_json::json!(true);
            entry["evidence_roots"] = serde_json::json!({"p":"/example"});
        }
        db.execute(
            "INSERT INTO suggestions VALUES ('s',?1)",
            [entry.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO reviews VALUES ('r',?1)",
            [sample["review"].to_string()],
        )
        .unwrap();
        drop(db);
        drop(Store::open(dir.path()).unwrap());
        let store = Store::open(dir.path()).unwrap();
        store
            .with_connection(|db| {
                let record: String =
                    db.query_row("SELECT record FROM suggestions", [], |r| r.get(0))?;
                let data: serde_json::Value = serde_json::from_str(&record)?;
                let draft = &data["suggestion"]["drafts"][0];
                assert_eq!(draft["number"], 1);
                assert_eq!(
                    draft["global_files"],
                    sample["entry"]["suggestion"]["global_files"]
                );
                assert_eq!(data["revised"], sample["entry"]["revised"]);
                assert_eq!(data["evidence_roots"], sample["entry"]["evidence_roots"]);
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn failed_draft_upgrade_rolls_back_the_entire_version_two_database() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("improve.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(include_str!("fixtures/v2.sql")).unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    let sample: serde_json::Value = serde_json::from_str(include_str!("fixtures/v2.json")).unwrap();
    db.execute(
        "INSERT INTO suggestions VALUES ('s',?1)",
        [sample["entry"].to_string()],
    )
    .unwrap();
    db.execute("INSERT INTO changes (suggestion,path,target,shown,planned,reported,backed,verified,difference,new_folders) VALUES ('s','rule','rule','rule',1,0,1,1,'{}',0)",[]).unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        Store::open(dir.path()),
        Err(ReviewError::DatabaseDamaged)
    ));
    assert_eq!(fs::read(path).unwrap(), before);
}

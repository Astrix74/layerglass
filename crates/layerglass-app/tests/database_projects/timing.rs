//! Compares scan times for an empty list, directories moved away, and existing projects on the same
//! simulated Mac.
use super::{CLI, INDEX, Mac, OPEN, database, fs};

#[test]
#[ignore = "run separately to measure app scan time in the shared build directory"]
fn scan_500_projects_with_10000_sessions() {
    use std::time::Instant;
    for tool in [OPEN, INDEX] {
        let mac = Mac::new();
        mac.home(
            if tool == OPEN {
                ".config/opencode/opencode.json"
            } else {
                ".zcode/cli/config.json"
            },
            "{}",
        );
        let core = mac.core();
        let measure = |expected| {
            let mut times = Vec::new();
            for _ in 0..8 {
                let start = Instant::now();
                let snapshot = core.scan().unwrap();
                times.push(start.elapsed());
                let rows = snapshot.project_rows(vec![]);
                assert_eq!(rows.len(), expected);
                if expected > 0 {
                    assert_eq!(rows[0].last_used, Some(10));
                }
            }
            times.remove(0);
            times.sort();
            times[3]
        };
        let base = measure(0);
        let db = database(&mac, tool);
        let cli = (tool == INDEX).then(|| database(&mac, CLI));
        let ids = "WITH RECURSIVE ids(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM ids WHERE n<9999)";
        let queries = if tool == OPEN {
            vec![
                (
                    &db,
                    "INSERT INTO project SELECT n,?1||n,1000,1000,NULL FROM ids WHERE n<500",
                ),
                (
                    &db,
                    "INSERT INTO session_v2 SELECT n%500,?1||(n%500),n+1000,NULL,NULL FROM ids",
                ),
            ]
        } else {
            db.execute_batch(
                "WITH RECURSIVE ids(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM ids WHERE n<499)
                INSERT INTO projects SELECT n,'local',0,1000 FROM ids;",
            )
            .unwrap();
            vec![
                (
                    &db,
                    "INSERT INTO project_roots SELECT n,?1||n,1 FROM ids WHERE n<500",
                ),
                (
                    &db,
                    "INSERT INTO tasks SELECT CAST(n AS TEXT),'local',n%500,?1||(n%500),n+1000,0,0,0,NULL FROM ids",
                ),
                (
                    cli.as_ref().unwrap(),
                    "INSERT INTO session SELECT n,?1||(n%500),NULL,'interactive',n+1000,NULL,NULL FROM ids",
                ),
            ]
        };
        for (connection, query) in queries {
            connection
                .execute(&format!("{ids} {query}"), [mac.path("project-").to_str()])
                .unwrap();
        }
        let missing = measure(0);
        for n in 0..500 {
            fs::create_dir(mac.path(&format!("project-{n}"))).unwrap();
        }
        let full = measure(500);
        eprintln!(
            "{tool} baseline {base:?}, missing {missing:?}, full {full:?}, added {:?}",
            full.saturating_sub(base)
        );
    }
}

//! Checks the project list using the app's private copy. The database can lack both title and
//! message tables.
mod test_mac;
#[path = "database_projects/timing.rs"]
mod timing;

use rusqlite::{Connection, params};
use std::fs;
use test_mac::Mac;

const OPEN: &str = ".local/share/opencode/opencode.db";
const INDEX: &str = ".zcode/v2/tasks-index.sqlite";
const CLI: &str = ".zcode/cli/db/db.sqlite";

fn database(mac: &Mac, path: &str) -> Connection {
    let db = Connection::open(mac.home(path, "")).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL;").unwrap();
    db.execute_batch(match path {
        OPEN => "CREATE TABLE project(id TEXT PRIMARY KEY, worktree, time_active, time_updated, time_archived);
                 CREATE TABLE session_v2(project_id TEXT, directory TEXT, time_updated, time_archived, parent_id);",
        INDEX => "CREATE TABLE projects(project_id TEXT PRIMARY KEY, host_id, deleted, updated_at);
                  CREATE TABLE project_roots(project_id TEXT, root_path TEXT, is_primary);
                  CREATE TABLE tasks(task_id TEXT, host_id TEXT, project_id TEXT, workspace_path TEXT, updated_at, archived, deleted, cli_deleted, worktree_root);",
        CLI => "CREATE TABLE session(id TEXT PRIMARY KEY, directory, owner_project_path, task_type, time_updated, time_archived, time_deleted);",
        _ => unreachable!(),
    }).unwrap();
    db
}

#[test]
fn one_row_for_both_databases_and_another_tool_with_the_latest_time() {
    let mac = Mac::new();
    mac.home(".config/opencode/opencode.json", "{}");
    mac.home("shared/.git/HEAD", "ref: refs/heads/main");
    let dir = mac.path("shared").display().to_string();
    mac.home(
        ".codex/config.toml",
        &format!("[projects.'{dir}']\ntrust_level = 'trusted'"),
    );
    let open = database(&mac, OPEN);
    open.execute(
        "INSERT INTO project VALUES('git',?1,31000,20000,NULL)",
        [&dir],
    )
    .unwrap();
    let index = database(&mac, INDEX);
    index
        .execute_batch("INSERT INTO projects VALUES('a','local',0,24000);")
        .unwrap();
    index
        .execute(
            "INSERT INTO project_roots VALUES('a',?1,1)",
            [format!("{dir}/./")],
        )
        .unwrap();
    index
        .execute(
            "INSERT INTO tasks VALUES('a1','local','a',?1,37000,0,0,0,NULL)",
            [&dir],
        )
        .unwrap();
    let cli = database(&mac, CLI);
    cli.execute(
        "INSERT INTO session VALUES('a1',?1,NULL,'interactive',38000,NULL,NULL)",
        [&dir],
    )
    .unwrap();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let rows = snapshot.project_rows(vec![]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tools.len(), 3);
    assert_eq!(rows[0].last_used, Some(38));
    assert_eq!(rows[0].tools.iter().filter(|t| t.used).count(), 2);
    assert_eq!(rows[0].id, layerglass_core::project_id(&mac.path("shared")));
    assert_eq!(
        fs::read_dir(mac.data.join("SessionCopies"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn opencode_with_only_a_database_keeps_real_directories_and_skips_archived_and_scratch() {
    let mac = Mac::new();
    let db = database(&mac, OPEN);
    db.execute_batch("INSERT INTO project VALUES('global','/',0,1000,NULL);")
        .unwrap();
    for (id, path, archived) in [
        ("plain", "scratch", None),
        ("old", "gone", Some(2)),
        ("scratch-example", "temporary", None),
    ] {
        mac.home(&format!("{path}/README"), "");
        db.execute(
            "INSERT INTO project VALUES(?1,?2,18000,11000,?3)",
            params![id, mac.path(path).to_str(), archived],
        )
        .unwrap();
    }
    for (project, path, updated, archived, parent) in [
        ("global", "notes", 12000, None, None),
        ("global", "notes//.", 19000, None, None),
        ("global", "notes/../notes", 18000, None, None),
        ("global", "archived", 22000, Some(1), None),
        ("global", "child", 23000, None, Some("parent")),
        ("global", "missing", 99000, None, None),
        ("old", "gone", 24000, None, None),
        ("scratch-example", "temporary", 26000, None, None),
    ] {
        if path != "missing" {
            mac.home(&format!("{path}/README"), "");
        }
        db.execute(
            "INSERT INTO session_v2 VALUES(?1,?2,?3,?4,?5)",
            params![project, mac.path(path).to_str(), updated, archived, parent],
        )
        .unwrap();
    }
    let core = mac.core();
    let rows = core.scan().unwrap().project_rows(vec![]);
    assert_eq!(
        rows.iter()
            .map(|p| (p.name.as_str(), p.last_used))
            .collect::<Vec<_>>(),
        [("notes", Some(19)), ("scratch", Some(18))]
    );
}

#[test]
fn zcode_project_roots_and_sessions_respect_the_desktop_deletions_and_archives() {
    let mac = Mac::new();
    let index = database(&mac, INDEX);
    let cli = database(&mac, CLI);
    let paths = [
        "primary",
        "secondary",
        "unassigned",
        "deleted",
        "remote",
        "removed",
        "archived",
        "fork",
        "child",
        "conversation",
        ".zcode/workspace/default",
        ".zcode/workspace/123",
        "workspace/default",
        "worktree",
        "deleting",
        "cli-deleted",
        "cli-archived",
    ];
    for path in paths {
        mac.home(&format!("{path}/README"), "");
    }
    mac.home(".zcode/v2/setting.json", &serde_json::json!({
        "recentProjects": [mac.path("deleted"), mac.path("conversation")],
        "lastWorkspaceSession": [{"kind":"local","workspacePath":mac.path("conversation"),"workspacePurpose":"conversation"}]
    }).to_string());
    index.execute_batch("INSERT INTO projects VALUES ('a','local',0,9000), ('b','local',1,30000), ('r','other',0,50000);").unwrap();
    for (id, path, primary) in [
        ("a", "primary", true),
        ("a", "secondary", false),
        ("b", "secondary", true),
        ("b", "deleted", false),
        ("r", "remote", true),
    ] {
        index
            .execute(
                "INSERT INTO project_roots VALUES(?1,?2,?3)",
                params![id, mac.path(path).to_str(), primary],
            )
            .unwrap();
    }
    for (path, archived, deleted) in [
        ("primary", false, false),
        ("unassigned", false, false),
        ("archived", true, false),
        ("removed", false, true),
    ] {
        index
            .execute(
                "INSERT INTO tasks VALUES(?1,'local',NULL,?2,11000,?3,?4,0,NULL)",
                params![path, mac.path(path).to_str(), archived, deleted],
            )
            .unwrap();
    }
    cli.execute_batch(
        "CREATE TABLE session_purge(session_id TEXT PRIMARY KEY);
        INSERT INTO session_purge VALUES('deleting');
        ALTER TABLE session ADD COLUMN workspace_id TEXT;",
    )
    .unwrap();
    for path in paths {
        if matches!(path, "secondary" | "unassigned") {
            continue;
        }
        let kind = match path {
            "child" => "subagent_child",
            "fork" => "fork",
            _ => "interactive",
        };
        cli.execute(
            "INSERT INTO session VALUES(?1,?2,?3,?4,17000,?5,?6,?7)",
            params![
                path,
                mac.path(path).to_str(),
                match path {
                    "worktree" => Some(mac.path("primary").display().to_string()),
                    _ => None,
                },
                kind,
                (path == "cli-archived").then_some(1),
                (path == "cli-deleted").then_some(1),
                (path == "remote").then_some("remote:ssh:host:22:test:/home")
            ],
        )
        .unwrap();
    }
    let core = mac.core();
    let rows = core.scan().unwrap().project_rows(vec![]);
    assert_eq!(
        rows.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(),
        [
            "~/workspace/default",
            "~/fork",
            "~/primary",
            "~/unassigned",
            "~/secondary"
        ]
    );
    assert_eq!(rows[3].last_used, Some(11));
    assert_eq!(rows[4].last_used, Some(9));
}

#[test]
fn corrupt_databases_and_unknown_schemas_leave_existing_sources_available() {
    let mac = Mac::new();
    mac.home(".config/opencode/opencode.json", "{}");
    mac.home("old/README", "");
    mac.home(
        ".zcode/v2/setting.json",
        &serde_json::json!({"recentProjects":[mac.path("old")]}).to_string(),
    );
    mac.home(INDEX, "corrupted");
    mac.home(OPEN, "corrupted");
    Connection::open(mac.home(CLI, ""))
        .unwrap()
        .execute_batch("CREATE TABLE session(directory);")
        .unwrap();
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let rows = snapshot.project_rows(vec![]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "old");
    assert_eq!(
        snapshot
            .setup_view(vec![])
            .installations
            .iter()
            .filter(|i| matches!(i.name.as_str(), "OpenCode" | "ZCode") && i.restricted)
            .count(),
        2
    );
    assert_eq!(
        fs::read_dir(mac.data.join("SessionCopies"))
            .unwrap()
            .count(),
        0
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A long history must not slow down what is asked about one task: `SQLite` has to know that a task
//! has few events and a type many (exploratory test, 12/27).

use captain_core::{Core, OpenOptions};
use rusqlite::Connection;

fn index_used(path: &std::path::Path) -> String {
    let sql = "EXPLAIN QUERY PLAN SELECT max(seq) FROM events WHERE entity = 'task'
               AND entity_id = 't1' AND type = 'task.updated' AND seq < 1000000";
    let conn = Connection::open(path).unwrap();
    conn.query_row(sql, [], |r| r.get(3)).unwrap()
}

#[test]
fn the_events_of_one_task_are_found_by_the_task() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("captain.db");
    Core::open(&path, &OpenOptions::default()).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
             INSERT INTO events (ts, actor, type, entity, entity_id, payload)
             SELECT '2026-12-27T00:00:00.000Z', 'user', 'task.updated', 'task', 't' || (i % 500), '{}'
             FROM n",
        )
        .unwrap();
    assert!(index_used(&path).contains("events_type"));
    let (core, _) = Core::open(&path, &OpenOptions::default()).unwrap();
    core.close().unwrap();
    let used = index_used(&path);
    assert!(used.contains("events_entity"), "{used}");
}

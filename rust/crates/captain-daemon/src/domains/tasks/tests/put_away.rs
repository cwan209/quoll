//! Cancelled tasks that go to the archive by themselves.

use captain_core::TaskIntent;

use super::*;
use crate::testkit::{init_repo, live_run, set_intent, sh_git};

async fn task(h: &Harness, title: &str) -> String {
    let t = h.ok("task.create", json!({"title": title})).await;
    t["task"]["id"].as_str().unwrap().to_owned()
}

async fn archived_after(h: &Harness, id: &str, minutes: i64) -> bool {
    h.rt.clock.advance(minutes * 60_000);
    h.domains.tasks.put_away_cancelled().await.unwrap();
    let t = h.ok("task.get", json!({"id": id})).await;
    !t["task"]["archivedAt"].is_null()
}

#[tokio::test]
async fn it_goes_with_its_work_kept_and_stays_once_it_is_back() {
    let h = Harness::new(true).await;
    let id = task(&h, "dropped").await;
    let w = h.domains.worktrees.ensure(&id).await.unwrap();
    let wip = Path::new(&w.path).join("wip.txt");
    std::fs::write(&wip, "x").unwrap();
    set_intent(&h.store, &id, TaskIntent::Cancelled);
    assert!(!archived_after(&h, &id, 0).await, "just cancelled");
    assert!(archived_after(&h, &id, 2).await);
    assert!(!wip.exists());
    let branch = format!("refs/heads/{}", w.branch);
    // Panics when git does not know it.
    sh_git(&h.ws, &["rev-parse", "--verify", &branch]);
    h.ok("task.unarchive", json!({"id": id})).await;
    for _ in 0..600 {
        if std::fs::read_to_string(&wip).is_ok_and(|t| t == "x") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(std::fs::read_to_string(&wip).unwrap(), "x");
    assert!(!archived_after(&h, &id, 60).await, "the person wants it");
}

#[tokio::test]
async fn one_on_screen_or_at_work_stays() {
    let h = Harness::new(true).await;
    let (open, busy) = (task(&h, "open").await, task(&h, "busy").await);
    live_run(&h.store, Some(&busy), RunRole::Worker);
    for id in [&open, &busy] {
        set_intent(&h.store, id, TaskIntent::Cancelled);
    }
    h.ok("task.onScreen", json!({"id": open})).await;
    assert!(!archived_after(&h, &open, 2).await);
    assert!(!archived_after(&h, &busy, 0).await);
    // The person went on to another page, and the app says nothing more.
    h.domains.tasks.leave.lock().unwrap().clear();
    assert!(archived_after(&h, &open, 0).await);
    assert!(!archived_after(&h, &busy, 0).await);
}

#[tokio::test]
async fn work_that_cannot_be_kept_holds_it() {
    let h = Harness::new(true).await;
    let id = task(&h, "vendored").await;
    let w = h.domains.worktrees.ensure(&id).await.unwrap();
    let inner = Path::new(&w.path).join("vendored");
    init_repo(&inner);
    set_intent(&h.store, &id, TaskIntent::Cancelled);
    assert!(!archived_after(&h, &id, 2).await);
    assert!(inner.exists());
}

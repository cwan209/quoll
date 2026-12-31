use std::sync::Arc;

use serde_json::json;

use super::super::landing::tests::Setup;
use super::*;

const QUIET: i64 = 45_000;

fn conflict(key: &str, head: &str) -> Value {
    json!({
        "type": "source.observed", "entityId": "s1",
        "payload": { "source": "gh", "itemKey": key, "change": {
            "kind": "pr.conflict", "observationKey": "k",
            "summary": format!("PR {key}: conflicts with its base"),
            "data": { "headRef": head },
        }},
    })
}

#[test]
fn each_merge_starts_the_wait_anew_but_not_for_ever() {
    assert_eq!(left(0, 0, None, QUIET), QUIET);
    assert_eq!(left(1_000, 1_000, Some(0), QUIET), QUIET, "heard before");
    assert_eq!(left(30_000, 0, Some(30_000), QUIET), QUIET);
    assert!(left(75_000, 0, Some(30_000), QUIET) <= 0);
    let end = AT_MOST * QUIET;
    assert_eq!(left(end - 1, 0, Some(end - 1), QUIET), 1);
}

/// A finished task, the conflict of its PR, and whether it is time for that.
async fn waiting(s: &Setup) -> (Observed, tokio::task::JoinHandle<bool>) {
    let t = s.work("a", "a.txt", "one\n").await;
    s.passed(&t);
    let event = conflict("acme/app#1", &s.wt.branch_of(&t.id));
    let o = Observed::of_event(&event).unwrap();
    s.ship.keep_news(&HashMap::from([("7".to_owned(), event)]));
    let (ship, it) = (Arc::clone(&s.ship), o.clone());
    let waits = tokio::spawn(async move { ship.is_time_for("7", &it).await });
    settle().await;
    (o, waits)
}

/// Real time enough for what was woken to look at the clock.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(100)).await;
}

#[tokio::test]
async fn a_conflict_goes_to_its_agent_once_merges_have_stopped() {
    let s = Setup::new();
    let (o, waits) = waiting(&s).await;
    s.rt.clock.advance(QUIET - 5_000);
    settle().await;
    s.ship.heard_merge(&o);
    s.rt.clock.advance(QUIET - 5_000);
    settle().await;
    assert!(!waits.is_finished(), "a merge came in between");
    s.rt.clock.advance(5_000);
    assert!(waits.await.unwrap());
}

#[tokio::test]
async fn of_two_conflicts_of_a_pr_only_the_later_is_dealt_with() {
    let s = Setup::new();
    let (o, waits) = waiting(&s).await;
    let later = conflict(&o.item_key, "x");
    let other = conflict("acme/app#2", "y");
    let more = [("8".to_owned(), later), ("9".to_owned(), other)];
    s.ship.keep_news(&HashMap::from(more));
    s.rt.clock.advance(QUIET);
    assert!(!waits.await.unwrap());
    let mut left: Vec<String> = s.ship.news.all().into_keys().collect();
    left.sort();
    assert_eq!(left, ["8", "9"]);
}

#[tokio::test]
async fn a_pr_that_is_ordered_to_be_merged_waits_for_nothing() {
    let s = Setup::new();
    let order = json!({ "https://github.com/acme/app/pull/1": {
        "words": "merge #1", "source": "m_1", "atMs": s.rt.clock.now_ms(), "solves": true,
    }});
    std::fs::create_dir_all(&s.home).unwrap();
    std::fs::write(
        s.home.join("captain-merge-when-green.json"),
        order.to_string(),
    )
    .unwrap();
    let (_, waits) = waiting(&s).await;
    assert!(waits.is_finished());
    assert!(waits.await.unwrap());
}

#[tokio::test]
async fn a_daemon_that_stops_leaves_it_to_the_next() {
    let s = Setup::new();
    let (_, waits) = waiting(&s).await;
    s.rt.shutdown.cancel();
    assert!(!waits.await.unwrap());
    assert!(s.ship.news.all().contains_key("7"));
}

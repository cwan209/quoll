//! What follows the answer to a failed check.

use captain_core::{RunRole, RunState};
use serde_json::json;

use super::super::tests::{asks, ended, record, started, task, until};
use crate::testkit::{Harness, RunCall, live_run};

fn state(h: &Harness, run: &str, to: &str) {
    let p = json!({"id": run, "to": to, "confidence": "certain", "signal": "hook"});
    let p = serde_json::from_value(p).unwrap();
    h.store
        .command_as("system", |c, ctx| c.run_transition(ctx, &p))
        .unwrap();
}

/// A task whose check failed, its leader, and the person's answer to the card.
async fn answered(h: &Harness, leader_is: &str) -> String {
    let id = task(h).await;
    let version = h.ok("task.get", json!({"id": id})).await["task"]["version"].clone();
    let p = json!({"id": id, "expectVersion": version, "patch": {"intent": "todo"}});
    h.ok("task.update", p).await;
    let leader = live_run(&h.store, Some(&id), RunRole::Leader).id;
    let now = h.store.query(|c| c.run_get(&leader)).unwrap().run.state;
    if now.as_str() != leader_is {
        state(h, &leader, leader_is);
    }
    let out = h.ok("task.verify", json!({"id": id})).await;
    let verdict = json!({"result": "fail", "passed": 0, "total": 1, "summary": "a backup is lost"});
    record(h, out["verifierRunId"].as_str().unwrap(), &id, verdict).await;
    until(|| asks(h, &id).len() == 1).await;
    let ask = asks(h, &id)[0].id.clone();
    h.ok("ask.route", json!({"id": ask, "routeTo": "user"}))
        .await;
    h.ok("ask.answer", json!({"id": ask, "text": "Go on mending"}))
        .await;
    let told = |call: &RunCall| matches!(call, RunCall::Send(run, text) if *run == leader && text.contains("Go on mending"));
    until(|| h.runs.calls().iter().any(told)).await;
    leader
}

/// The next check has not begun: it is still kept for the end of the leader's turn.
fn waits(h: &Harness) -> bool {
    h.rt.config.home.join("verify-after-turn.json").exists()
}

/// Real Claude, 12/28: the leader's status changed 39 ms before its turn began, and the work was
/// checked again as it was while the leader was having it mended.
#[tokio::test]
async fn an_idle_leader_that_was_just_told_has_not_ended_its_turn() {
    let h = Harness::with_vars(&[("CAPTAIN_AUTO_VERIFY", "1")]).await;
    let leader = answered(&h, "idle").await;
    ended(&h, &leader).await;
    assert!(waits(&h), "its turn has not begun");
    state(&h, &leader, "working");
    ended(&h, &leader).await;
    assert!(waits(&h), "late news from before the turn");
    state(&h, &leader, "idle");
    ended(&h, &leader).await;
    until(|| started(&h).len() == 2).await;
}

#[tokio::test]
async fn a_leader_told_in_the_middle_of_a_turn_has_ended_it_when_it_is_idle() {
    let h = Harness::with_vars(&[("CAPTAIN_AUTO_VERIFY", "1")]).await;
    let leader = answered(&h, "working").await;
    state(&h, &leader, "idle");
    ended(&h, &leader).await;
    until(|| started(&h).len() == 2).await;
}

#[tokio::test]
async fn a_leader_that_is_gone_ends_no_turn() {
    let h = Harness::with_vars(&[("CAPTAIN_AUTO_VERIFY", "1")]).await;
    let leader = answered(&h, "idle").await;
    let run = h.store.query(|c| c.run_get(&leader)).unwrap().run;
    h.rt.bus
        .emit(&crate::run_control::RunChanged(captain_core::Run {
            state: RunState::Exited,
            ..run
        }));
    until(|| started(&h).len() == 2).await;
}

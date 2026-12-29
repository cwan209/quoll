use serde_json::{Value, json};

use super::super::tests::{intent, record, started, until};
use super::*;
use crate::testkit::{Harness, RunCall};

fn params(result: &str, passed: i64, total: i64, summary: &str) -> RecordParams {
    let v = json!({"result": result, "passed": passed, "total": total, "summary": summary});
    serde_json::from_value(v).unwrap()
}

const HELD: &str = "Everything held.\nDetails:\n- Tried a locked file: held, the others moved\n- Tried a full disk: held\n- Tried a stop half-way: held";
const STUCK: &str = "A move waits for good once its disk is gone.\n- [fail] the disk goes away: no undo, no way to give up\nDetails:\n- Tried pulling the disk: fault, it waits";

#[test]
fn both_halves_make_one_verdict() {
    let all = params("pass", 3, 3, "all 3 criteria hold");
    let one = both(&all, &params("partial", 0, 1, STUCK));
    assert_eq!(
        (one.result, one.passed, one.total),
        (VerdictResult::Partial, Some(2), Some(3))
    );
    assert_eq!(one.summary, STUCK);

    let some = params(
        "partial",
        2,
        3,
        "A button is cut off.\n- [fail] buttons: cut off\n- [pass] pages\nDetails: seen at 390",
    );
    let one = both(&some, &params("partial", 0, 1, STUCK));
    assert_eq!(one.passed, Some(2));
    assert_eq!(
        one.summary,
        "A move waits for good once its disk is gone.\nA button is cut off.\n- [fail] the disk goes away: no undo, no way to give up\n- [fail] buttons: cut off\n- [pass] pages\nDetails:\nseen at 390\n- Tried pulling the disk: fault, it waits"
    );

    let one = both(&all, &params("pass", 1, 1, HELD));
    assert_eq!((one.result, one.passed), (VerdictResult::Pass, Some(3)));
    assert!(
        one.summary
            .starts_with("all 3 criteria hold\nDetails:\n- Tried a locked"),
        "{}",
        one.summary
    );
}

async fn library(h: &Harness) -> (String, String, String) {
    let new = |p: Value| async move { h.ok("task.create", p).await["task"].clone() };
    let root = new(
        json!({"title": "library", "brief": "b", "acceptance": "1. it works\n2. it looks right"}),
    )
    .await;
    let mover =
        new(json!({"title": "mover", "brief": "b", "acceptance": "1. x", "parentId": root["id"]}))
            .await;
    let p = json!({"id": mover["id"], "expectVersion": mover["version"], "patch": {"verify": "own", "intent": "done"}});
    h.ok("task.update", p).await;
    let id = root["id"].as_str().unwrap().to_owned();
    let out = h.ok("task.verify", json!({"id": id})).await;
    let runs = out["verifierRunIds"].as_array().unwrap();
    assert_eq!(runs.len(), 2, "{out}");
    let run = |i: usize| runs[i].as_str().unwrap().to_owned();
    (id, run(0), run(1))
}

async fn verdicts(h: &Harness, id: &str) -> Vec<Value> {
    let out = h.ok("verdict.list", json!({"taskId": id})).await;
    out["items"].as_array().unwrap().clone()
}

#[tokio::test]
async fn one_looks_at_the_criteria_and_one_makes_it_go_wrong() {
    let h = Harness::new(true).await;
    let (id, judge, breaker) = library(&h).await;
    let said: Vec<String> = started(&h).into_iter().map(|r| r.brief).collect();
    let [.., first, second] = said.as_slice() else {
        panic!("{said:?}")
    };
    assert!(first.contains("# Verify: library") && !first.contains("Tried <what"));
    assert!(second.contains("# Make it go wrong: library") && second.contains("- mover"));
    assert!(!second.contains("These are all of them"), "{second}");

    let v = json!({"result": "partial", "passed": 0, "total": 1, "summary": STUCK});
    record(&h, &breaker, &id, v).await;
    assert!(verdicts(&h, &id).await.is_empty(), "waits for the other");
    let v = json!({"result": "pass", "passed": 2, "total": 2, "summary": "all 2 criteria hold"});
    record(&h, &judge, &id, v).await;
    let all = verdicts(&h, &id).await;
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (&all[0]["result"], &all[0]["passed"]),
        (&json!("partial"), &json!(1))
    );
    assert!(all[0]["summary"].as_str().unwrap().contains("disk"));
}

#[tokio::test]
async fn each_half_is_stopped_once_it_has_answered() {
    let h = Harness::new(true).await;
    let (id, judge, breaker) = library(&h).await;
    let stopped = |run: &str| {
        let is_it = |c: &RunCall| matches!(c, RunCall::Stop(r) if r == run);
        h.runs.calls().iter().filter(|c| is_it(c)).count()
    };
    let v = json!({"result": "pass", "passed": 1, "total": 1, "summary": HELD});
    record(&h, &breaker, &id, v).await;
    until(|| stopped(&breaker) == 1).await;
    assert_eq!(stopped(&judge), 0, "still at work");
    assert!(verdicts(&h, &id).await.is_empty());
    let v = json!({"result": "pass", "passed": 2, "total": 2, "summary": "all 2 criteria hold"});
    record(&h, &judge, &id, v).await;
    until(|| stopped(&judge) == 1).await;
    until(|| intent(&h, &id) == captain_core::TaskIntent::Done).await;
    assert_eq!(verdicts(&h, &id).await.len(), 1);
}

#[tokio::test]
async fn a_pass_needs_both_and_something_tried() {
    let h = Harness::new(true).await;
    let (id, judge, breaker) = library(&h).await;
    let v = json!({"result": "pass", "passed": 2, "total": 2, "summary": "all 2 criteria hold"});
    record(&h, &judge, &id, v).await;
    let intent = |h: &Harness| h.store.query(|c| c.task_get(&id)).unwrap().task.task.intent;
    assert_ne!(intent(&h), captain_core::TaskIntent::Done);
    let lazy = params("pass", 1, 1, "Everything held.");
    assert!(
        h.domains
            .verify
            .record_from_verifier(&breaker, &lazy)
            .is_err()
    );
    let v = json!({"result": "pass", "passed": 1, "total": 1, "summary": HELD});
    record(&h, &breaker, &id, v).await;
    super::super::tests::until(|| intent(&h) == captain_core::TaskIntent::Done).await;
}

#[tokio::test]
async fn verifiers_somebody_chose_do_the_whole_check() {
    let h = Harness::new(true).await;
    let (id, ..) = library(&h).await;
    h.domains.verify.lock().in_flight.remove(&id);
    let p = json!({"id": id, "verifiers": ["haiku", "opus"]});
    let out = h.ok("task.verify", p).await;
    assert_eq!(out["verifierRunIds"].as_array().unwrap().len(), 2);
    assert!(
        started(&h)
            .pop()
            .unwrap()
            .brief
            .contains("A mistake here costs a lot")
    );
}

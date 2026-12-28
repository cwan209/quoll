use std::path::PathBuf;

use serde_json::{Value, json};

use super::super::tests::{intent, record, started, until};
use crate::testkit::{Harness, commit_file, sh_git};

const FAULT: &str = "The page is cut off.\n- [fail] the web page is wider than the phone: a button is out of reach\n- [pass] the list";

/// A task with one commit, and where its work is.
async fn made(h: &Harness) -> (String, PathBuf) {
    let p =
        json!({"title": "library", "brief": "b", "acceptance": "1. the list\n2. the page fits"});
    let id = h.ok("task.create", p).await["task"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let at = PathBuf::from(h.domains.worktrees.ensure(&id).await.unwrap().path);
    commit_file(&at, "a.txt", "one\n");
    (id, at)
}

/// The run of a new check, and what it was told.
async fn check(h: &Harness, id: &str) -> (String, String) {
    let v = h.store.query(|c| c.task_get(id)).unwrap().task.task.version;
    let p = json!({"id": id, "expectVersion": v, "patch": {"intent": "verify"}});
    h.ok("task.update", p).await;
    let out = h.ok("task.verify", json!({"id": id})).await;
    let run = out["verifierRunId"].as_str().unwrap().to_owned();
    (run, started(h).pop().unwrap().brief)
}

/// It failed and went back to its worker.
async fn failed(h: &Harness, id: &str, run: &str, said: Value) {
    record(h, run, id, said).await;
    until(|| intent(h, id) != captain_core::TaskIntent::Verify).await;
}

fn fault() -> Value {
    json!({"result": "partial", "passed": 1, "total": 2, "summary": FAULT})
}

#[tokio::test]
async fn after_a_repair_only_the_repair_is_checked() {
    let h = Harness::new(true).await;
    let (id, at) = made(&h).await;
    let (run, first) = check(&h, &id).await;
    assert!(!first.contains("## Checked before the repair"), "{first}");
    let checked = sh_git(&at, &["rev-parse", "HEAD"]);
    failed(&h, &id, &run, fault()).await;
    commit_file(&at, "a.txt", "two\n");
    let (run, again) = check(&h, &id).await;
    for said in [
        "## Checked before the repair",
        "- [fail] the web page is wider than the phone",
        "- [pass] the list",
        &format!("git diff {}..HEAD", checked.trim()),
    ] {
        assert!(again.contains(said), "{said}\n{again}");
    }
    // The fault was on a page: whoever opened none did not see it mended.
    let v = json!({"result": "pass", "passed": 2, "total": 2, "summary": "all 2 criteria hold"});
    let p = serde_json::from_value(v).unwrap();
    let no = h.domains.verify.record_from_verifier(&run, &p);
    assert!(
        no.unwrap_err()
            .body
            .message
            .contains("wider than the phone")
    );
}

/// 14 of 14 criteria held, and the fault was in what a subtask asked for.
#[tokio::test]
async fn a_fault_that_belongs_to_no_criterion_is_told_too() {
    let h = Harness::new(true).await;
    let (id, at) = made(&h).await;
    let (run, _) = check(&h, &id).await;
    let v = json!({"result": "partial", "passed": 2, "total": 2,
        "summary": "The big picture cuts the canoeist off.\n- [pass] the list\n- [pass] the rest"});
    failed(&h, &id, &run, v).await;
    commit_file(&at, "a.txt", "two\n");
    let (run, again) = check(&h, &id).await;
    let since = again.split("## Checked before the repair").nth(1);
    let since = since.unwrap_or_else(|| panic!("{again}"));
    assert!(
        since.contains("- The big picture cuts the canoeist off."),
        "{since}"
    );
    // One that is only counted could be anything: all is checked again.
    let v = json!({"result": "partial", "passed": 1, "total": 2, "summary": "One is missing."});
    failed(&h, &id, &run, v).await;
    commit_file(&at, "a.txt", "three\n");
    let (_, again) = check(&h, &id).await;
    assert!(!again.contains("## Checked before the repair"), "{again}");
}

/// A leader asks what to do about a fault right after the check that found it.
#[tokio::test]
async fn an_answer_since_is_told_and_the_rest_is_not_checked_again() {
    let h = Harness::new(true).await;
    let (id, at) = made(&h).await;
    let (run, _) = check(&h, &id).await;
    failed(&h, &id, &run, fault()).await;
    let p =
        json!({"taskId": id, "kind": "question", "body": "Keep the old disks?", "routeTo": "user"});
    let ask = h.ok("ask.create", p).await["ask"]["id"].clone();
    h.rt.clock.advance(1000);
    let p = json!({"id": ask, "text": "keep them as they are"});
    h.ok("ask.answer", p).await;
    commit_file(&at, "a.txt", "two\n");
    let (_, again) = check(&h, &id).await;
    let since = again.split("## Checked before the repair").nth(1);
    let since = since.unwrap_or_else(|| panic!("{again}"));
    assert!(
        since.contains("The person answered: keep them as they are"),
        "{since}"
    );
}

async fn reword(h: &Harness, id: &str, patch: Value) {
    let v = h.store.query(|c| c.task_get(id)).unwrap().task.task.version;
    let p = json!({"id": id, "expectVersion": v, "patch": patch});
    h.ok("task.update", p).await;
}

/// The person accepted a fault, and its criterion says so now.
#[tokio::test]
async fn one_reworded_criterion_is_checked_and_the_rest_is_not() {
    let h = Harness::new(true).await;
    let (id, _) = made(&h).await;
    let (run, _) = check(&h, &id).await;
    failed(&h, &id, &run, fault()).await;
    let new = "2. the page fits, but for the old phones";
    reword(
        &h,
        &id,
        json!({"acceptance": format!("1. the list\n{new}")}),
    )
    .await;
    let (run, again) = check(&h, &id).await;
    let since = again.split("## Checked before the repair").nth(1);
    let since = since.unwrap_or_else(|| panic!("{again}"));
    assert!(since.contains("Nothing was committed since then."));
    assert!(since.contains(&format!(
        "whatever the earlier check said of it:\n- {new}\n"
    )));
    assert!(!since.contains("- 1. the list"), "{since}");
    // Another number of criteria, all of them new, or a new brief: whole.
    failed(&h, &id, &run, fault()).await;
    for patch in [
        json!({"acceptance": format!("1. the list\n{new}\n3. offline")}),
        json!({"acceptance": "1. a\n2. b"}),
        json!({"acceptance": format!("1. the list\n{new}"), "brief": "other"}),
    ] {
        reword(&h, &id, patch).await;
        let (run, again) = check(&h, &id).await;
        assert!(!again.contains("## Checked before the repair"), "{again}");
        failed(&h, &id, &run, fault()).await;
    }
}

#[tokio::test]
async fn the_same_work_by_the_same_words_is_checked_whole() {
    let h = Harness::new(true).await;
    let (id, _) = made(&h).await;
    let (run, _) = check(&h, &id).await;
    failed(&h, &id, &run, fault()).await;
    let (_, again) = check(&h, &id).await;
    assert!(!again.contains("## Checked before the repair"), "{again}");
}

#[tokio::test]
async fn what_nobody_could_check_is_checked_whole() {
    let h = Harness::new(true).await;
    let (id, at) = made(&h).await;
    let (run, _) = check(&h, &id).await;
    let said = format!("{FAULT}\n- [unchecked] the other: no network");
    let v = json!({"result": "partial", "passed": 1, "total": 2, "summary": said});
    failed(&h, &id, &run, v).await;
    commit_file(&at, "a.txt", "two\n");
    let (_, again) = check(&h, &id).await;
    assert!(!again.contains("## Checked before the repair"), "{again}");
}

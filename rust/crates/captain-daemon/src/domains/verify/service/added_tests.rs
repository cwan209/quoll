use std::path::{Path, PathBuf};

use captain_core::TaskIntent;
use serde_json::{Value, json};

use super::super::tests::{intent, record, started, until};
use super::new_items;
use crate::testkit::{Harness, commit_file, set_intent_as, sh_git};

const TITLE: &str = "## Passed before";
const TWO: &str = "1. the list\n2. the page fits";

async fn made(h: &Harness) -> (String, PathBuf) {
    let p = json!({"title": "library", "brief": "a library", "acceptance": TWO});
    let id = h.ok("task.create", p).await["task"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let at = PathBuf::from(h.domains.worktrees.ensure(&id).await.unwrap().path);
    commit_file(&at, "a.txt", "one\n");
    (id, at)
}

async fn set(h: &Harness, id: &str, patch: Value) {
    let v = h.store.query(|c| c.task_get(id)).unwrap().task.task.version;
    let p = json!({"id": id, "expectVersion": v, "patch": patch});
    h.ok("task.update", p).await;
}

/// The run of a new check, and what it was told.
async fn check(h: &Harness, id: &str) -> (String, String) {
    set(h, id, json!({"intent": "verify"})).await;
    let out = h.ok("task.verify", json!({"id": id})).await;
    let run = out["verifierRunId"].as_str().unwrap().to_owned();
    (run, started(h).pop().unwrap().brief)
}

async fn passes(h: &Harness, id: &str, run: &str) {
    let v = json!({"result": "pass", "passed": 2, "total": 2,
        "summary": "all hold\n- [pass] the list: there\n- [pass] the page fits: seen"});
    record(h, run, id, v).await;
    until(|| intent(h, id) == TaskIntent::Done).await;
    assert_eq!(intent(h, id), TaskIntent::Done);
}

async fn passed(h: &Harness) -> (String, PathBuf, String) {
    let (id, at) = made(h).await;
    let (run, first) = check(h, &id).await;
    assert!(!first.contains(TITLE), "{first}");
    let sha = sh_git(&at, &["rev-parse", "HEAD"]).trim().to_owned();
    passes(h, &id, &run).await;
    (id, at, sha)
}

fn told(brief: &str) -> &str {
    let part = brief.split_once(TITLE);
    part.unwrap_or_else(|| panic!("checked whole: {brief}")).1
}

/// Real Claude, 12/31: one more wish, and everything was checked again.
#[tokio::test]
async fn after_one_more_wish_only_that_is_checked() {
    let h = Harness::new(true).await;
    let (id, at, sha) = passed(&h).await;
    let more = json!({"intent": "todo", "acceptance": format!("1. it prints\n{}", "2. the list\n3. the page fits"),
        "brief": "a library\nand it prints"});
    set(&h, &id, more).await;
    commit_file(&at, "a.txt", "two\n");
    let (_, again) = check(&h, &id).await;
    let since = told(&again);
    for said in [
        "- [pass] the list: there",
        &format!("`git diff {sha}..HEAD`"),
        "new words:\n- it prints\n\nNew in the brief:\n- and it prints\n\n",
    ] {
        assert!(since.contains(said), "{said}\n{since}");
    }
}

/// The check that the wish stopped takes nothing from the one that passed before it.
#[tokio::test]
async fn a_check_that_was_dropped_changes_nothing() {
    let h = Harness::new(true).await;
    let (id, at, sha) = passed(&h).await;
    commit_file(&at, "a.txt", "two\n");
    set(&h, &id, json!({"intent": "todo"})).await;
    let (first, _) = check(&h, &id).await;
    let calls = started(&h).len();
    set(&h, &id, json!({"acceptance": format!("{TWO}\n3. offline")})).await;
    until(|| started(&h).len() > calls).await;
    let again = started(&h).pop().unwrap().brief;
    assert!(told(&again).contains(&sha), "{again}");
    assert!(told(&again).contains("new words:\n- offline"), "{first}");
}

/// The task was done on its tests in between, which no verifier saw: what it was asked for then is
/// new to the next one (exploratory round 289).
#[tokio::test]
async fn a_wish_that_was_done_on_its_tests_is_named() {
    let h = Harness::new(true).await;
    let (id, at, sha) = passed(&h).await;
    let more = json!({"intent": "todo", "acceptance": format!("{TWO}\n3. it prints")});
    set(&h, &id, more).await;
    commit_file(&at, "a.txt", "two\n");
    set_intent_as(&h.store, "system", &id, TaskIntent::Done);
    let (_, again) = check(&h, &id).await;
    assert!(told(&again).contains(&sha), "{again}");
    assert!(told(&again).contains("new words:\n- it prints"), "{again}");
}

/// A small task is done on its tests, and its verifier comes after that: the same for the next wish.
#[tokio::test]
async fn a_wish_after_a_check_of_done_work_is_named() {
    let h = Harness::new(true).await;
    let (id, at) = made(&h).await;
    let check_done = async || {
        set_intent_as(&h.store, "system", &id, TaskIntent::Done);
        let out = h.ok("task.verify", json!({"id": id})).await;
        let run = out["verifierRunId"].as_str().unwrap().to_owned();
        (run, started(&h).pop().unwrap().brief)
    };
    let (run, first) = check_done().await;
    assert!(!first.contains(TITLE), "{first}");
    passes(&h, &id, &run).await;
    let kept = format!("refs/captain/passed/{id}");
    until(|| sh_git(&at, &["for-each-ref"]).contains(&kept)).await;
    let more = json!({"intent": "todo", "acceptance": format!("{TWO}\n3. it prints")});
    set(&h, &id, more).await;
    commit_file(&at, "a.txt", "two\n");
    let (_, again) = check_done().await;
    assert!(told(&again).contains("new words:\n- it prints"), "{again}");
}

#[tokio::test]
async fn what_nobody_can_tell_apart_is_checked_whole() {
    let h = Harness::new(true).await;
    let (id, at, _) = passed(&h).await;
    // The same work by the same words.
    let (run, again) = check(&h, &id).await;
    assert!(!again.contains(TITLE), "{again}");
    passes(&h, &id, &run).await;
    for patch in [
        json!({"intent": "todo", "acceptance": "1. a\n2. b"}),
        json!({"intent": "todo", "brief": "something else"}),
    ] {
        set(&h, &id, patch).await;
        let (run, again) = check(&h, &id).await;
        assert!(!again.contains(TITLE), "{again}");
        passes(&h, &id, &run).await;
    }
    set(
        &h,
        &id,
        json!({"intent": "todo", "acceptance": "1. a\n2. b\n3. c"}),
    )
    .await;
    std::fs::write(Path::new(&at).join("a.txt"), "not committed\n").unwrap();
    let (_, again) = check(&h, &id).await;
    assert!(!again.contains(TITLE), "{again}");
}

#[test]
fn numbers_do_not_count_and_a_line_under_an_item_does() {
    let old = "1. a\n2. b\n   more";
    assert_eq!(new_items(old, "1. b\n   more\n2. a"), Some(vec![]));
    let new = new_items(old, "1. a\n2. b\n   less").unwrap();
    assert_eq!(new, ["b\n   less"]);
    assert_eq!(new_items(old, "1. c"), None);
}

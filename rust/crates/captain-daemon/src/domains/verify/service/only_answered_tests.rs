use std::path::Path;

use captain_core::{RunRole, TaskIntent};
use serde_json::{Value, json};

use super::super::proven::tests::{Seen, seen};
use super::super::tests::{intent, started, task, until};
use crate::domain::CallOptions;
use crate::testkit::{Harness, commit_file};

async fn by_worker(s: &Seen, method: &str, p: Value) {
    let worker = s.h.agent(RunRole::Worker, Some(&s.id));
    let done = s.h.call_as(&worker, method, p, CallOptions::default());
    done.await.unwrap();
}

async fn hands_over(s: &Seen) {
    let v = s.h.ok("task.get", json!({"id": s.id})).await["task"]["version"].clone();
    let p = json!({"id": s.id, "expectVersion": v, "patch": {"intent": "verify"}});
    by_worker(s, "task.update", p).await;
}

fn done(s: &Seen) -> bool {
    intent(&s.h, &s.id) == TaskIntent::Done
}

/// A subtask that was done on its tests and got a comment on its diff. Its thread.
async fn commented() -> (Seen, String) {
    let h = Harness::with_vars(&[("CAPTAIN_AUTO_VERIFY", "1")]).await;
    let root = task(&h).await;
    let p = json!({"title": "s", "brief": "do it", "acceptance": "1. it works", "parentId": root});
    let sub = h.ok("task.create", p).await["task"]["id"].clone();
    let s = seen(h, sub.as_str().unwrap().to_owned()).await;
    commit_file(Path::new(&s.worker.cwd), "a.txt", "new\n");
    s.runs("exit 1 # test", true, true, |_| ()).await;
    hands_over(&s).await;
    until(|| done(&s)).await;
    // From now on only a verifier could pass it.
    s.runs("exit 1 # test", false, true, |_| ()).await;
    let p = json!({"taskId": s.id, "comments": [{"path": "a.txt", "side": "new", "line": 1,
        "endLine": 1, "quote": "new", "body": "why new?"}]});
    let out = s.h.ok("comment.review", p).await;
    assert_eq!(out["reopened"], true);
    let thread = out["threads"][0]["id"].as_str().unwrap().to_owned();
    (s, thread)
}

async fn answers(s: &Seen, thread: &str) {
    let p = json!({"threadId": thread, "body": "because the old one is gone"});
    by_worker(s, "comment.reply", p).await;
}

fn checks(s: &Seen) -> usize {
    let verifiers = started(&s.h).into_iter();
    verifiers.filter(|r| r.role == RunRole::Verifier).count()
}

#[tokio::test]
async fn a_question_that_was_answered_brings_no_new_check() {
    let (s, thread) = commented().await;
    answers(&s, &thread).await;
    hands_over(&s).await;
    until(|| done(&s)).await;
    assert_eq!(checks(&s), 0);
}

#[tokio::test]
async fn what_was_changed_or_not_answered_is_checked() {
    let (s, _) = commented().await;
    hands_over(&s).await;
    until(|| checks(&s) == 1).await;
    assert!(!done(&s), "no answer");

    let (s, thread) = commented().await;
    answers(&s, &thread).await;
    commit_file(Path::new(&s.worker.cwd), "a.txt", "newer\n");
    hands_over(&s).await;
    until(|| checks(&s) == 1).await;
    assert!(!done(&s), "a commit");

    let (s, thread) = commented().await;
    answers(&s, &thread).await;
    std::fs::write(Path::new(&s.worker.cwd).join("a.txt"), "left\n").unwrap();
    hands_over(&s).await;
    until(|| checks(&s) == 1).await;
    assert!(!done(&s), "an edit nobody committed");
}

#[tokio::test]
async fn another_request_beside_the_comment_is_checked() {
    let (s, thread) = commented().await;
    answers(&s, &thread).await;
    let how = "message";
    let words = "and rename the file";
    crate::domains::policies::typed_input::note_person_words(&s.h.store, &s.worker, words, how);
    hands_over(&s).await;
    until(|| checks(&s) == 1).await;
    assert!(!done(&s));
}

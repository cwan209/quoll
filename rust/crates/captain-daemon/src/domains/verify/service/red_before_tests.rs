use std::path::Path;

use captain_core::{AskState, RunRole};
use serde_json::json;

use super::failures;
use crate::domains::verify::service::tests::{asks, config, task};
use crate::testkit::{Harness, RunCall, sh_git};

const RED: &str = "echo run >> ../../ran; grep -q ok old.txt || { echo \"FAIL old.test.js in $PWD (3 ms)\"; echo \"$(ls | wc -l) passed\"; exit 1; }";

fn told(h: &Harness, needle: &str) -> usize {
    let is = |c: &&RunCall| matches!(c, RunCall::Send(_, t) if t.contains(needle));
    h.runs.calls().iter().filter(is).count()
}

/// A task with work of its own in `file`.
async fn worked(h: &Harness, file: &str) -> String {
    let id = task(h).await;
    let at = h.domains.worktrees.ensure(&id).await.unwrap().path;
    std::fs::write(Path::new(&at).join(file), "ok").unwrap();
    sh_git(Path::new(&at), &["add", "-A"]);
    sh_git(Path::new(&at), &["commit", "-qm", "work"]);
    h.agent(RunRole::Worker, Some(&id));
    id
}

#[tokio::test]
async fn what_failed_before_the_task_too_is_not_its_workers_to_mend() {
    let h = Harness::with_vars(&[("CAPTAIN_WORKER_HANDOVER", "1")]).await;
    config(&h, &json!({"verify": {"commands": [RED]}}));
    let (one, two) = (worked(&h, "a.txt").await, worked(&h, "b.txt").await);
    for id in [&one, &two] {
        let out = h.ok("task.verify", json!({"id": id})).await;
        let said = out["verdict"]["summary"].as_str().unwrap().to_owned();
        assert_eq!(out["verdict"]["result"], "fail");
        assert!(said.contains("It fails the same way without"), "{said}");
        let open = asks(&h, id);
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].state, AskState::Open);
        assert!(open[0].body.contains("the commit the task started from"));
    }
    assert_eq!(told(&h, "Your work did not cause this"), 2);
    assert_eq!(told(&h, "Fix this"), 0);
    let trees = &h.rt.config.worktrees_dir;
    let ran = std::fs::read_to_string(trees.parent().unwrap().join("ran")).unwrap();
    assert_eq!(ran.lines().count(), 3, "once for both on the old commit");
    let left = std::fs::read_dir(trees).unwrap().flatten();
    let left: Vec<_> = left.map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 2, "the copy is gone: {left:?}");
}

#[tokio::test]
async fn what_the_task_broke_is() {
    let h = Harness::new(true).await;
    let broke = "if [ -e a.txt ]; then echo 'FAIL old.test.js'; exit 1; fi";
    let other = "echo FAIL $(ls | grep -c a.txt); exit 1";
    let own = "echo FAIL a.txt; exit 1";
    for command in [broke, other, own] {
        config(&h, &json!({"verify": {"commands": [command]}}));
        let id = worked(&h, "a.txt").await;
        let before = told(&h, "Fix this");
        let out = h.ok("task.verify", json!({"id": id})).await;
        let said = out["verdict"]["summary"].as_str().unwrap().to_owned();
        assert!(!said.contains("It fails the same way"), "{said}");
        assert_eq!(told(&h, "Fix this"), before + 1);
    }
}

#[test]
fn the_same_failures_are_known_again() {
    let same = |a: &str, b: &str| {
        let (a, b) = (
            failures(a, Path::new("/w/one")),
            failures(b, Path::new("/w/two")),
        );
        !a.is_empty() && a == b
    };
    for (a, b) in [
        (
            " FAIL  src/old.test.ts > adds 3ms\n Tests  1 failed | 12 passed (13)\n Start at 10:11:12",
            " FAIL  src/old.test.ts > adds 14ms\n Tests  1 failed | 15 passed (16)\n Start at 10:15:12",
        ),
        (
            "FAILED tests/test_a.py::test_x - assert 1 == 2\n==== 1 failed, 3 passed in 0.12s ====",
            "FAILED tests/test_a.py::test_x - assert 1 == 2\n===== 1 failed, 13 passed in 1.12s =====",
        ),
        (
            "thread 'a::b' (4596) panicked at src/a.rs:3:5:\ntest result: FAILED. 7 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
            "thread 'a::b' (871) panicked at src/a.rs:3:5:\ntest result: FAILED. 9 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.30s",
        ),
        (
            "/w/one/src/a.ts(3,5): error TS2322: no",
            "/w/two/src/a.ts(3,5): error TS2322: no",
        ),
        ("not ok 4 - adds\nok 5 - b", "ok 4 - new\nnot ok 5 - adds"),
        (
            "--- FAIL: TestA (0.00s)\nFAIL",
            "--- FAIL: TestA (0.31s)\nFAIL",
        ),
    ] {
        assert!(same(a, b), "{a}");
    }
    for (a, b) in [
        ("(exit code 1)", "(exit code 1)"),
        ("Tests 1 failed | 3 passed", "Tests 2 failed | 3 passed"),
        ("FAIL a.test.ts", "FAIL b.test.ts"),
        (
            "FAIL a.test.ts",
            "FAIL a.test.ts\nError: Cannot find module 'x'",
        ),
        ("a.ts(3,5): error TS1", "a.ts(4,5): error TS1"),
        ("assertionError: 1 != 2", "AssertionError: 1 != 3"),
    ] {
        assert!(!same(a, b), "{a}");
    }
}

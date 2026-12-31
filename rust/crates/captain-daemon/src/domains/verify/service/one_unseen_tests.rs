use std::path::Path;

use captain_core::{AskState, TaskIntent, VerdictResult};
use serde_json::json;

use super::super::proven::tests::{Seen, seen};
use super::super::tests::{asks, intent, record, task, until};
use super::{LEAD, told};
use crate::testkit::{Harness, commit_file};

const ONE: &str = "Typing did not work.\n- [pass] a\n- [pass] b\n- [unchecked] the page: no input";

/// Its worker's tests end as `ok`, then a verifier leaves `summary`.
async fn checked(ok: bool, passed: i64, summary: &str, verify: Option<&str>) -> Seen {
    let h = Harness::new(true).await;
    let id = task(&h).await;
    let version = h.ok("task.get", json!({"id": id})).await["task"]["version"].clone();
    let mut patch = json!({"acceptance": "1. a\n2. b\n3. the page"});
    if let Some(v) = verify {
        patch["verify"] = json!(v);
    }
    let p = json!({"id": id, "expectVersion": version, "patch": patch});
    h.ok("task.update", p).await;
    let s = seen(h, id).await;
    commit_file(Path::new(&s.worker.cwd), "a.txt", "new\n");
    s.runs("run # test", ok, true, |_| ()).await;
    let out = s.h.ok("task.verify", json!({"id": s.id})).await;
    let run = out["verifierRunId"].as_str().unwrap().to_owned();
    let v = json!({"result": "partial", "passed": passed, "total": 3, "summary": summary});
    record(&s.h, &run, &s.id, v).await;
    until(|| intent(&s.h, &s.id) == TaskIntent::Done || cards(&s) > 0).await;
    s
}

fn cards(s: &Seen) -> usize {
    let open = asks(&s.h, &s.id);
    open.iter().filter(|a| a.state == AskState::Open).count()
}

#[tokio::test]
async fn one_point_nobody_could_check_is_told_and_no_card() {
    let s = checked(true, 2, ONE, None).await;
    assert_eq!(intent(&s.h, &s.id), TaskIntent::Done);
    assert_eq!(cards(&s), 0);
    let last =
        s.h.store
            .query(|c| c.verdict_list(&s.id))
            .unwrap()
            .remove(0);
    assert_eq!(last.result, VerdictResult::Pass);
    assert_eq!((last.passed, last.total), (Some(2), Some(3)));
    assert_eq!(last.summary, format!("{LEAD}\n{ONE}"));
    let news = s.h.store.query(|c| Ok(told(c, &s.id).unwrap())).unwrap();
    assert!(news.contains("checked: \"the page: no input\"."), "{news}");
}

#[tokio::test]
async fn failed_tests_and_what_costs_a_lot_are_the_persons() {
    let two = "No.\n- [pass] a\n- [unchecked] b: no\n- [unchecked] c: no";
    let failed = "No.\n- [pass] a\n- [pass] b\n- [fail] the page: empty";
    for (ok, passed, summary, verify) in [
        (false, 2, ONE, None),
        (true, 1, two, None),
        (true, 2, failed, None),
        (true, 2, ONE, Some("own")),
    ] {
        let s = checked(ok, passed, summary, verify).await;
        assert_eq!(cards(&s), 1, "{summary}");
        assert_eq!(intent(&s.h, &s.id), TaskIntent::Todo);
        let news = s.h.store.query(|c| Ok(told(c, &s.id).unwrap())).unwrap();
        assert_eq!(news, "");
    }
}

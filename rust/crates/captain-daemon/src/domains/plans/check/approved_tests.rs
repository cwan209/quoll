use serde_json::json;

use crate::domain::CallOptions;
use crate::domains::plans::check::tests::{checker, notes, starts};
use crate::testkit::{Harness, RunCall, settle};

async fn drafts(h: &Harness) -> (String, String) {
    let mut ids: Vec<String> = Vec::new();
    for title in ["root", "api"] {
        let mut p = json!({"title": title, "brief": "b", "acceptance": "a", "phase": "draft"});
        if let Some(root) = ids.first() {
            p["parentId"] = json!(root);
        }
        let made = h.ok("task.create", p).await;
        ids.push(made["task"]["id"].as_str().unwrap().to_owned());
    }
    (ids[0].clone(), ids[1].clone())
}

async fn check(h: &Harness, root: &str) -> String {
    let out = h.ok("plan.check", json!({"id": root})).await;
    out["runId"].as_str().unwrap().to_owned()
}

async fn approve(h: &Harness, id: &str) {
    let v = h.ok("task.get", json!({"id": id})).await["task"]["version"].clone();
    h.ok("plan.approve", json!({"id": id, "expectVersion": v}))
        .await;
    settle().await;
}

fn stopped(h: &Harness, run: &str) -> bool {
    h.runs.calls().contains(&RunCall::Stop(run.to_owned()))
}

#[tokio::test]
async fn approving_a_plan_ends_its_check_and_starts_no_other() {
    let h = Harness::new(true).await;
    let (root, _) = drafts(&h).await;
    let run = check(&h, &root).await;
    approve(&h, &root).await;
    assert!(stopped(&h, &run), "{:?}", h.runs.calls());
    let said = notes(&h, &root);
    assert!(
        said.iter()
            .any(|n| n.contains("the check was stopped, no findings so far")
                || n.contains("the check was stopped, 0")),
        "{said:?}"
    );
    // A checker that ends without its summary is started again, but not this one.
    assert_eq!(starts(&h).len(), 1);
    let late = h
        .call_as(
            &checker(&run, &root),
            "plan.checked",
            json!({"summary": "late"}),
            CallOptions::default(),
        )
        .await;
    assert!(late.is_err());
}

#[tokio::test]
async fn a_change_to_the_draft_leaves_the_check_alone() {
    let h = Harness::new(true).await;
    let (root, _) = drafts(&h).await;
    let run = check(&h, &root).await;
    let v = h.ok("task.get", json!({"id": root})).await["task"]["version"].clone();
    h.ok(
        "task.update",
        json!({"id": root, "expectVersion": v, "patch": {"brief": "other"}}),
    )
    .await;
    settle().await;
    assert!(!stopped(&h, &run));
}

/// The person split a task that is approved already: its check goes on when something is approved in it.
#[tokio::test]
async fn the_check_of_a_tree_that_was_no_draft_goes_on() {
    let h = Harness::new(true).await;
    let (root, _) = super::super::tests::split(&h).await;
    let run = check(&h, &root).await;
    approve(&h, &root).await;
    assert!(!stopped(&h, &run));
}

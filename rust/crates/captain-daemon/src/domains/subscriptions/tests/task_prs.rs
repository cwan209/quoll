//! `task.prs`: what the task page's PR strip shows.

use super::*;
use crate::domains::subscriptions::pr_links::record_pr;
use crate::testkit::set_intent;

fn snap(extra: Value) -> Value {
    let mut s = json!({"state": "OPEN", "draft": false, "title": "Add login", "checks": null,
        "reviewDecision": null, "mergeable": "MERGEABLE", "headSha": "abc", "comments": []});
    for (k, v) in extra.as_object().unwrap() {
        s[k] = v.clone();
    }
    s
}

const KEY: &str = "acme/app#12";

fn to(h: &H, run: &captain_core::Run, state: captain_core::RunState) {
    let p = captain_core::domains::runs::TransitionParams {
        id: run.id.clone(),
        to: state,
        confidence: captain_core::Confidence::Certain,
        signal: None,
        exit_code: None,
    };
    h.store
        .command_as("system", |c, ctx| c.run_transition(ctx, &p))
        .unwrap();
}

async fn prs(h: &H, id: &str) -> Value {
    h.ok("task.prs", json!({"id": id})).await
}

/// A task whose worker opened PR 12, and the run.
async fn with_pr() -> (H, Task, captain_core::Run) {
    let h = H::new().await;
    let task = create(&h.store, json!({"title": "Login"}));
    let run = live_run(&h.store, Some(&task.id), RunRole::Worker);
    h.watch
        .subscriptions
        .links
        .attach(&task.id, KEY, URL, "opened by its worker")
        .unwrap();
    (h, task, run)
}

#[tokio::test(start_paused = true)]
async fn says_who_is_on_a_failing_check() {
    let (h, task, run) = with_pr().await;
    let r = prs(&h, &task.id).await;
    let p = &r["items"][0];
    assert_eq!((&p["title"], &p["status"]), (&Value::Null, &Value::Null));
    assert_eq!(p["doing"]["state"], "none");
    assert_eq!(p["taskId"], task.id);

    h.observe(&[(KEY, snap(json!({"checks": "PENDING"})))], &[]);
    let p = &prs(&h, &task.id).await["items"][0];
    assert_eq!(p["title"], "Add login");
    assert_eq!(p["doing"]["state"], "watching");

    h.observe(
        &[(KEY, snap(json!({"checks": "FAILURE"})))],
        &[(
            KEY,
            change(
                "pr.ci_failed",
                "ci_failed@abc",
                "CI failed on abc",
                json!({}),
            ),
        )],
    );
    wait().await;
    let d = prs(&h, &task.id).await["items"][0]["doing"].clone();
    assert_eq!((&d["state"], &d["about"]), (&json!("told"), &json!("ci")));
    assert_eq!(d["runId"], run.id);
    to(&h, &run, captain_core::RunState::Working);
    assert_eq!(
        prs(&h, &task.id).await["items"][0]["doing"]["state"],
        "working"
    );
    // The fix is pushed: what it was told about is over, though it still works.
    h.observe(&[(KEY, snap(json!({"checks": "PENDING"})))], &[]);
    let d = prs(&h, &task.id).await["items"][0]["doing"].clone();
    assert_eq!(d["state"], "watching");
    // It fails again and the agent is gone.
    h.observe(&[(KEY, snap(json!({"checks": "FAILURE"})))], &[]);
    to(&h, &run, captain_core::RunState::Exited);
    let d = prs(&h, &task.id).await["items"][0]["doing"].clone();
    assert_eq!((&d["state"], &d["about"]), (&json!("nobody"), &json!("ci")));
}

#[tokio::test(start_paused = true)]
async fn a_finished_trees_pr_is_the_persons_and_shows_on_the_main_task() {
    let h = H::new().await;
    h.watch(json!({"source": "gh", "match": {"kind": {"eq": "pr.conflict"}}, "actions": [{"do": "ask_user"}]}));
    let root = create(&h.store, json!({"title": "Login"}));
    let child = create(&h.store, json!({"title": "SMS", "parentId": root.id}));
    let other = create(&h.store, json!({"title": "Other"}));
    record_pr(&h.store, &child.id, URL);
    record_pr(&h.store, &root.id, URL);
    set_intent(&h.store, &child.id, captain_core::TaskIntent::Done);
    h.observe(
        &[(KEY, snap(json!({"mergeable": "CONFLICTING"})))],
        &[(
            KEY,
            change(
                "pr.conflict",
                "conflict@abc",
                "conflicts with its base",
                json!({}),
            ),
        )],
    );
    wait().await;
    let r = prs(&h, &root.id).await;
    assert_eq!(r["items"].as_array().unwrap().len(), 1);
    let p = &r["items"][0];
    assert_eq!(p["taskId"], child.id);
    let d = &p["doing"];
    assert_eq!(
        (&d["state"], &d["about"]),
        (&json!("you"), &json!("conflict"))
    );
    assert_eq!(d["askId"], h.open_asks()[0].id);
    assert_eq!(prs(&h, &other.id).await, json!({"items": [], "failed": []}));
}

#[tokio::test(start_paused = true)]
async fn a_push_that_failed_is_listed_while_its_card_is_open() {
    let h = H::new().await;
    let task = create(&h.store, json!({"title": "Docs"}));
    let card = |how: &str, text: &str| {
        let p = captain_core::CreateAskParams {
            goes_on_with: None,
            reason: None,
            options: Vec::new(),
            body: format!("Task {} \"Docs\"{how}{text}", task.id),
            task_id: Some(task.id.clone()),
            run_id: None,
            kind: Some(captain_core::AskKind::Event),
            route_to: Some("user".into()),
            request_id: None,
        };
        h.store
            .command_as("system", |c, ctx| c.ask_create(ctx, &p))
            .unwrap();
    };
    let passed = " passed verification. ";
    card(
        crate::domains::git::ship::UNVERIFIED_MARK,
        "Could not push captain/t_1 to origin: remote: denied",
    );
    card(
        passed,
        "Pushed captain/t_1, but gh could not open a PR: not logged in",
    );
    card(
        passed,
        "There is no PR host, so Quoll merges finished work into main itself, but",
    );
    let mut got: Vec<(String, String)> = prs(&h, &task.id).await["failed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            assert_eq!(f["branch"], "captain/t_1");
            let s = |k: &str| f[k].as_str().unwrap().to_owned();
            (s("step"), s("reason"))
        })
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("open".to_owned(), "not logged in".to_owned()),
            ("push".to_owned(), "remote: denied".to_owned())
        ]
    );
}

/// A finished task's PR goes back to its agent without a subscription: the strip said "no agent is
/// on it" in red while one was, and after its work was pushed (exploratory test, 12/23).
#[tokio::test(start_paused = true)]
async fn a_finished_tasks_pr_that_went_back_to_its_agent() {
    let (h, task, run) = with_pr().await;
    let log = |text: &str| {
        let p = captain_core::domains::tasks::LogParams {
            id: task.id.clone(),
            kind: "note".into(),
            text: text.into(),
        };
        h.store
            .command_as("system", |c, ctx| c.task_log(ctx, &p))
            .unwrap();
    };
    let review = snap(json!({"reviewDecision": "CHANGES_REQUESTED"}));
    h.observe(&[(KEY, review)], &[]);
    let doing = async || prs(&h, &task.id).await["items"][0]["doing"].clone();
    assert_eq!(doing().await["state"], "nobody");
    log("its PR needs work: review: @kim asked for changes; sent back to its agent (1 of 5)");
    assert_eq!(doing().await["state"], "told");
    to(&h, &run, captain_core::RunState::Working);
    let d = doing().await;
    assert_eq!(
        (&d["state"], &d["about"]),
        (&json!("working"), &json!("review"))
    );
    assert_eq!(d["runId"], run.id);
    log("Pushed captain/t_1; it already has a PR: u");
    let d = doing().await;
    assert_eq!(
        (&d["state"], &d["about"]),
        (&json!("watching"), &json!("review"))
    );
    // Another trouble on top, answered too: the review still waits for its reviewer.
    log("its PR needs work: CI: its CI fails; sent back to its agent (1 of 2)");
    assert_eq!(doing().await["state"], "watching");
    let both = snap(json!({"reviewDecision": "CHANGES_REQUESTED", "checks": "FAILURE"}));
    h.observe(&[(KEY, both.clone())], &[]);
    assert_eq!(doing().await["about"], "ci");
    log("Pushed captain/t_1; it already has a PR: u");
    assert_eq!(doing().await["about"], "review");
    // It changed nothing: the card is the person's.
    let card = captain_core::CreateAskParams {
        goes_on_with: None,
        reason: Some(captain_protocol::AskReason::PrNeedsYou),
        options: Vec::new(),
        body: format!(
            "Task t_1 \"Login\" passed verification. Its PR needs you: @kim asked for changes, and its agent changed nothing. It said: its CI fails\nReopen\n{URL}"
        ),
        task_id: Some(task.id.clone()),
        run_id: None,
        kind: Some(captain_core::AskKind::Event),
        route_to: Some("user".into()),
        request_id: None,
    };
    h.store
        .command_as("system", |c, ctx| c.ask_create(ctx, &card))
        .unwrap();
    log("Its PR needs you: x");
    let d = doing().await;
    assert_eq!(d["state"], "you");
    // Passing checks do not settle a review, an approval does.
    for (kind, left) in [("pr.ci_passed", 1), ("pr.approved", 0)] {
        let news = change(kind, kind, "news", json!({}));
        h.observe(&[(KEY, both.clone())], &[(KEY, news)]);
        wait().await;
        assert_eq!(h.open_asks().len(), left, "{kind}");
    }
}

/// A PR the person put on the task had failing checks, and the page said that Quoll was on it: its
/// agent had been sent back for the task's own.
#[tokio::test(start_paused = true)]
async fn nobody_is_on_a_pr_put_there_by_hand() {
    let (h, task, _run) = with_pr().await;
    let theirs = captain_core::domains::wiki::ArtifactAddParams {
        task_id: task.id.clone(),
        kind: "pr".into(),
        ref_: "https://github.com/acme/web/pull/3".into(),
        title: None,
        state: None,
    };
    let note = captain_core::domains::tasks::LogParams {
        id: task.id.clone(),
        kind: "note".into(),
        text: "its PR needs work: CI: its CI fails; sent back to its agent (1 of 2)".into(),
    };
    h.store
        .command_as("user", |c, ctx| c.artifact_add(ctx, &theirs))
        .unwrap();
    h.store
        .command_as("system", |c, ctx| c.task_log(ctx, &note))
        .unwrap();
    let failing = snap(json!({"checks": "FAILURE"}));
    h.observe(&[(KEY, failing.clone()), ("acme/web#3", failing)], &[]);
    let items = prs(&h, &task.id).await["items"].clone();
    let state = |key: &str| {
        let of_it = items.as_array().unwrap().iter().find(|p| p["key"] == key);
        of_it.unwrap()["doing"]["state"].clone()
    };
    assert_eq!(state(KEY), "told");
    assert_eq!(state("acme/web#3"), "nobody");
}

/// `gh` could not open it, so the person did, after the task was done.
#[tokio::test(start_paused = true)]
async fn a_pr_opened_by_hand_for_a_finished_task_is_shown() {
    let h = H::new().await;
    let task = create(&h.store, json!({"title": "Login"}));
    set_intent(&h.store, &task.id, captain_core::TaskIntent::Done);
    let links = &h.watch.subscriptions.links;
    let add = || links.attach(&task.id, KEY, URL, "its branch").unwrap();
    assert!(add());
    assert!(!add());
    let shown = prs(&h, &task.id).await;
    assert_eq!(shown["items"].as_array().unwrap().len(), 1);
    assert_eq!(shown["items"][0]["key"], KEY);
    // Shipping looks after it: a subscription would do so twice.
    assert!(links.tasks_of(KEY).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn all_prs_has_every_main_task_with_one() {
    let h = H::new().await;
    let all = async || h.ok("task.allPrs", json!({})).await["trees"].clone();
    assert_eq!(all().await, json!([]));
    let root = create(&h.store, json!({"title": "Login"}));
    let child = create(&h.store, json!({"title": "SMS", "parentId": root.id}));
    let gone = create(&h.store, json!({"title": "Old"}));
    create(&h.store, json!({"title": "No PR"}));
    record_pr(&h.store, &child.id, URL);
    record_pr(&h.store, &root.id, "https://github.com/acme/web/pull/3");
    record_pr(&h.store, &gone.id, "https://github.com/acme/web/pull/4");
    set_intent(&h.store, &gone.id, captain_core::TaskIntent::Done);
    h.ok("task.archive", json!({"id": gone.id})).await;
    h.observe(&[(KEY, snap(json!({"checks": "PENDING"})))], &[]);
    let trees = all().await;
    assert_eq!(trees.as_array().unwrap().len(), 1, "{trees}");
    assert_eq!(trees[0]["rootId"], root.id);
    let one = prs(&h, &root.id).await;
    assert_eq!(one["items"].as_array().unwrap().len(), 2);
    assert_eq!(trees[0]["items"], one["items"]);
    assert_eq!(trees[0]["failed"], one["failed"]);
}

/// An agent split its work into two PRs and only the upper one was known (Luke, 12/29).
#[tokio::test(start_paused = true)]
async fn the_pr_that_a_tasks_pr_stands_on_is_its_own_once_its_agent_named_it() {
    for done in [true, false] {
        let h = H::new().await;
        let root = create(&h.store, json!({"title": "Search"}));
        let task = create(&h.store, json!({"title": "Two PRs", "parentId": root.id}));
        if done {
            set_intent(&h.store, &task.id, captain_core::TaskIntent::Done);
        }
        let links = &h.watch.subscriptions.links;
        assert!(links.attach(&task.id, KEY, URL, "its branch").unwrap());
        let lower = "https://github.com/acme/app/pull/11";
        let pr = |url: &str, head: &str, base: &str, author: &str| {
            json!({"state": "OPEN", "url": url, "headRef": head, "baseRef": base,
                "author": author, "viewer": "me", "comments": []})
        };
        let look = |author: &str| {
            let (up, low) = (
                pr(URL, "top", "low", "me"),
                pr(lower, "low", "main", author),
            );
            h.observe(&[(KEY, up), ("acme/app#11", low)], &[]);
            links.attach_below().unwrap();
        };
        let count = async || prs(&h, &root.id).await["items"].as_array().unwrap().len();
        // The person's own PR, which the task was built on.
        look("me");
        assert_eq!(count().await, 1);
        let log = captain_core::domains::tasks::LogParams {
            id: task.id.clone(),
            kind: "evidence".into(),
            text: format!("Opened {lower} and {URL}"),
        };
        h.store
            .command_as("system", |c, ctx| c.task_log(ctx, &log))
            .unwrap();
        look("someone");
        assert_eq!(count().await, 1);
        look("me");
        look("me");
        assert_eq!(count().await, 2);
        if done {
            continue;
        }
        // The lower one is merged first; the task's work is in with the upper one.
        let merged = json!({"state": "MERGED"});
        let upper = pr(URL, "top", "main", "me");
        for (key, up, over) in [("acme/app#11", &upper, false), (KEY, &merged, true)] {
            h.observe(
                &[("acme/app#11", merged.clone()), (KEY, up.clone())],
                &[(key, change("pr.merged", "merged", "merged", json!({})))],
            );
            wait().await;
            assert_eq!(h.task(&task.id).intent.as_str() == "verify", over, "{key}");
        }
    }
}

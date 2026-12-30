//! What programs write on a PR is no card (Luke, 12/30: three of them for one PR).

use super::*;

const KEY: &str = "acme/app#12";

/// The PR with comments of `(id, author, is an app, text)`, as the source stores it.
fn snap(comments: &[(&str, &str, bool, &str)]) -> Value {
    let comments: Vec<Value> = comments
        .iter()
        .map(|(id, who, bot, text)| {
            json!({"id": id, "kind": "comment", "author": who, "association": "NONE", "bot": bot,
                "trusted": false, "url": format!("{URL}#issuecomment-{id}"), "body": text})
        })
        .collect();
    json!({"repo": "acme/app", "number": 12, "url": URL, "title": "Fix it", "author": "luke",
        "viewer": "luke", "state": "OPEN", "draft": false, "headRef": "feature", "headSha": "abc",
        "mergeable": "MERGEABLE", "reviewDecision": null, "checks": null, "comments": comments})
}

fn said(id: &str, who: &str, report: Option<&str>) -> Value {
    let mut extra = json!({"commentId": id, "author": who, "association": "NONE", "trusted": false,
        "commentUrl": format!("{URL}#issuecomment-{id}")});
    if let Some(report) = report {
        extra["report"] = json!(report);
    }
    let summary = format!("new comment by @{who}");
    change("pr.commented", &format!("comment@{id}"), &summary, extra)
}

const ALL: [(&str, &str, bool, &str); 3] = [
    ("1", "owners-app", true, "Needs a review by @acme/web"),
    ("2", "github-actions", true, "Quality Gate: Error"),
    ("3", "ana", false, "Why this way?"),
];

fn news() -> [(&'static str, Value); 3] {
    [
        (KEY, said("1", "owners-app", Some("nothing"))),
        (KEY, said("2", "github-actions", Some("trouble"))),
        (KEY, said("3", "ana", None)),
    ]
}

fn own_watch(h: &H, task: Option<&str>) {
    let actions = if task.is_some() {
        "wake_run"
    } else {
        "ask_user"
    };
    h.watch_as(
        "system",
        json!({"taskId": task, "source": "gh", "actions": [{"do": actions}],
        "match": {"kind": {"eq": "pr.commented"}, "itemKey": {"eq": KEY}}}),
    );
}

#[tokio::test(start_paused = true)]
async fn the_agent_gets_the_failure_and_the_person_only_what_a_person_wrote() {
    let h = H::new().await;
    let t = create(&h.store, json!({"title": "fix", "noRepo": true}));
    let worker = live_run(&h.store, Some(&t.id), RunRole::Worker);
    own_watch(&h, Some(&t.id));
    h.observe(&[(KEY, snap(&ALL))], &news());
    wait().await;
    let asks = h.open_asks();
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert!(asks[0].body.contains("@ana") && asks[0].body.contains("Why this way?"));
    let sends = h.sends();
    assert_eq!(sends.len(), 1, "{sends:?}");
    assert_eq!(sends[0].0, worker.id);
    assert!(sends[0].1.contains("new comment by @github-actions"));
    assert!(sends[0].1.contains("A program wrote this"));
    assert!(
        !sends[0].1.contains("Quality Gate"),
        "its text stays outside"
    );
}

#[tokio::test(start_paused = true)]
async fn without_an_agent_a_failure_is_a_card_and_a_watch_of_the_person_asks_for_all() {
    let h = H::new().await;
    h.store
        .command_as("user", |c, ctx| {
            c.source_set(
                ctx,
                &serde_json::from_value(json!({"source": h.source, "config": {"prs": [KEY]}}))
                    .unwrap(),
            )
        })
        .unwrap();
    own_watch(&h, None);
    h.observe(&[(KEY, snap(&ALL))], &news());
    wait().await;
    let count = |who: &str| {
        h.open_asks()
            .iter()
            .filter(|a| a.body.contains(who))
            .count()
    };
    assert_eq!(
        (
            count("by @owners-app"),
            count("by @github-actions"),
            count("by @ana")
        ),
        (0, 1, 1)
    );

    let h = H::new().await;
    h.watch(json!({"source": "gh", "match": {"kind": {"eq": "pr.commented"}}, "actions": [{"do": "ask_user"}]}));
    h.observe(&[(KEY, snap(&ALL))], &news());
    wait().await;
    let asks = h.open_asks();
    let parts = captain_protocol::pr_card::comments(&asks[0].body).len();
    assert_eq!((asks.len(), parts), (1, 3));
}

/// Cards that an older Quoll made: it did not store who is an app.
#[tokio::test(start_paused = true)]
async fn an_old_card_that_only_informs_goes() {
    let h = H::new().await;
    let t = create(&h.store, json!({"title": "fix", "noRepo": true}));
    own_watch(&h, Some(&t.id));
    for (id, who, _, text) in ALL {
        let p = captain_core::CreateAskParams {
            body: format!("PR {KEY}: new comment by @{who}\n{URL}#issuecomment-{id}\n{text}"),
            task_id: Some(t.id.clone()),
            kind: Some(captain_core::AskKind::Event),
            route_to: Some("user".into()),
            ..captain_core::CreateAskParams::default()
        };
        let author = format!("source:{}", h.source);
        h.store
            .command_as(&author, |c, ctx| c.ask_create(ctx, &p))
            .unwrap();
    }
    h.rt.clock.advance(1000);
    h.observe(&[(KEY, snap(&ALL))], &[]);
    wait().await;
    h.watch.subscriptions.service.retire_finished().unwrap();
    let left = h.open_asks();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.iter().all(|a| !a.body.contains("owners-app")));
}

/// Three cards for one PR, and nobody's words get lost on the way to one (Luke, 12/30).
#[tokio::test(start_paused = true)]
async fn what_people_wrote_on_one_pr_is_one_card_until_each_has_an_answer() {
    let h = H::new().await;
    let t = create(&h.store, json!({"title": "fix", "noRepo": true}));
    own_watch(&h, Some(&t.id));
    let at = |mut s: Value| {
        for (n, c) in s["comments"].as_array_mut().unwrap().iter_mut().enumerate() {
            c["at"] = json!(format!("2026-12-30T00:0{n}:00Z"));
        }
        s
    };
    let (ana, ben) = (
        ("1", "ana", false, "Why?"),
        ("2", "ben", false, "Add a test"),
    );
    h.observe(&[(KEY, at(snap(&[ana])))], &[(KEY, said("1", "ana", None))]);
    wait().await;
    h.observe(
        &[(KEY, at(snap(&[ana, ben])))],
        &[(KEY, said("2", "ben", None))],
    );
    wait().await;
    let asks = h.open_asks();
    assert_eq!(asks.len(), 1, "{asks:?}");
    let has = |w: &str| asks[0].body.contains(w);
    assert!(has("@ana") && has("Why?") && has("@ben") && has("Add a test"));

    let answers = |all: &[(&str, &str, bool, &str)]| {
        h.rt.clock.advance(1000);
        h.observe(&[(KEY, at(snap(all)))], &[]);
        h.watch.subscriptions.service.retire_finished().unwrap();
        h.open_asks().len()
    };
    let to_ana = ("3", "luke", false, "@ana because");
    let to_ben = ("4", "luke", false, "@ben done");
    assert_eq!(answers(&[ana, ben, to_ana]), 1);
    assert_eq!(answers(&[ana, ben, to_ana, to_ben]), 0);
}

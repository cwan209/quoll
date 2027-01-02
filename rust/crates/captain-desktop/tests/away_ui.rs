//! Headless tests of the lines that say in the chat what happened while the person was away.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::here::{self, Here};
use captain_desktop::app::routes::Route;
use captain_desktop::store::model::{Ask, Data, Node};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

/// How many seconds ago the person left. They are back as the app opens.
const LEFT: i64 = 2_530;

fn iso(ago: i64) -> String {
    let at = jiff::Timestamp::now().as_second() - ago;
    jiff::Timestamp::from_second(at).unwrap().to_string()
}

fn row(turn: &str, origin: &str, kind: &str, body: &str, at: i64) -> Value {
    json!({"id": format!("m_{turn}_{kind}"), "runId": "r_1", "turnId": turn, "origin": origin,
        "kind": kind, "body": body, "ok": null, "createdAt": iso(at)})
}

fn data() -> Data {
    let node = |(id, state): (&str, &str)| Node {
        id: format!("t_{id}"),
        title: format!("Task {id}"),
        display_state: state.into(),
        updated_at: Some(iso(2_000)),
        ..Node::default()
    };
    Data {
        nodes: [("a", "done"), ("b", "running"), ("c", "running")]
            .map(node)
            .into(),
        loaded: true,
        connected: true,
        ..Data::default()
    }
}

fn open(cx: &mut TestAppContext, data: &Data) -> support::TestApp {
    let dir = tempfile::tempdir().unwrap();
    let last = jiff::Timestamp::now().as_second() - LEFT;
    std::fs::write(here::path(dir.path()), format!("{{\"last\": {last}}}")).unwrap();
    cx.update(|cx| cx.set_global(Here::at(here::path(dir.path()))));
    let app = support::open(cx, data.clone());
    let page = json!({"nextCursor": null, "items": [
        row("t_1", "user", "user_text", "Do the three of them", 3_000),
        row("t_1", "user", "assistant_text", "Started.", 2_999),
        row("t_2", "agent", "user_text", "Task t_a \"Task a\" is now done (by run r_1).", 2_000),
        row("t_2", "captain_say", "assistant_text", "Task a is done.", 1_999),
        row("t_3", "captain_say", "assistant_text", "The disk is nearly full.", 1_998),
    ]});
    let prs = json!({"trees": [{"rootId": "t_a", "failed": [], "items": [{"taskId": "t_a",
        "url": "https://github.com/o/r/pull/7", "key": "o/r#7", "title": "Task a",
        "status": {"state": "OPEN", "draft": false, "checks": "SUCCESS", "review": null,
            "mergeable": "MERGEABLE", "headSha": "a"}}]}]});
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(match m {
                    "captain.history" => page.clone(),
                    "task.allPrs" => prs.clone(),
                    _ => json!({}),
                })
            });
            let mut d = data.clone();
            d.bumps.insert("captain".into(), 1);
            d.bumps.insert("task".into(), 1);
            s.set_data(d, cx);
        });
    });
    support::wait(cx, 2_500);
    app
}

fn messages(app: &support::TestApp, cx: &mut TestAppContext) -> usize {
    app.window(cx, |w, _| {
        (0..9)
            .filter(|i| w.try_find(format!("captain-msg-{i}")).is_some())
            .count()
    })
}

#[gpui_kit::test]
fn what_happened_meanwhile_stands_under_the_chat_as_it_was_then(cx: &mut TestAppContext) {
    let mut d = data();
    d.loose_asks.push(Ask {
        id: "a_1".into(),
        task_id: Some("t_b".into()),
        kind: "question".into(),
        state: "open".into(),
        route_to: "user".into(),
        body: "Old accounts too?".into(),
        created_at: Some(iso(2_000)),
        ..Ask::default()
    });
    let app = open(cx, &d);
    app.window(cx, |w, _| {
        let line = w.find("away-line").bounds();
        // Under the last message from before, and over the box.
        assert!(line.top() > w.find("captain-msg-2").bounds().top());
        let news = w.find("away-news").bounds();
        assert!(news.bottom() <= w.find("captain-input").bounds().top());
        assert!(w.try_find("away-pr-7").is_some());
    });
    // "Task a is done." is folded into the lines; what they do not say stays.
    assert_eq!(messages(&app, cx), 3);
    app.window(cx, |w, cx| w.click("away-said", cx));
    assert_eq!(messages(&app, cx), 4);

    app.window(cx, |w, cx| w.click("away-look-0", cx));
    assert!(matches!(app.route(cx), Route::Task { id, .. } if id == "t_b"));
}

#[gpui_kit::test]
fn nothing_is_said_when_nothing_happened(cx: &mut TestAppContext) {
    let mut d = data();
    d.nodes.remove(0);
    let app = open(cx, &d);
    app.window(cx, |w, _| assert!(w.try_find("away-line").is_none()));
    assert_eq!(messages(&app, cx), 4);
}

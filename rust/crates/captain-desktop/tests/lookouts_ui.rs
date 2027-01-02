//! Headless tests of 看着: the switches in the sidebar, a lookout's page and its card.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::routes::Route;
use captain_desktop::store::model::{Ask, Data};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

fn calling() -> Value {
    json!({"id": "si_1", "key": "#7", "title": "Checkout fails", "state": "called",
        "why": "用户付不了款", "askId": "a_1", "seenAt": "2027-01-01T00:00:00Z",
        "triage": {"headline": "每 5 单有 1 单付不了款", "cause": "#482",
            "job": {"label": "准备撤回的 PR", "text": "Revert #482"}}})
}

fn lookouts(calls: bool) -> Value {
    let one = |id: &str, name: &str, on: bool| {
        json!({"id": id, "name": name, "on": on,
        "url": "https://x.example", "callWhen": "用户用不了",
        "lastLookedAt": "2027-01-01T00:00:00Z"})
    };
    let calling = if calls { json!([calling()]) } else { json!([]) };
    json!([{"lookout": one("lo_0a1b2c3d", "线上事故", true), "calling": calling},
        {"lookout": one("lo_1a1b2c3d", "测试环境", false), "calling": []}])
}

fn data(calls: bool) -> Data {
    let mut d = Data {
        lookouts: serde_json::from_value(lookouts(calls)).unwrap(),
        ..support::sample()
    };
    d.loose_asks.clear();
    if calls {
        d.loose_asks.push(Ask {
            id: "a_1".into(),
            kind: "stuck".into(),
            body: "线上事故: Checkout fails".into(),
            state: "open".into(),
            ..Ask::default()
        });
    }
    d
}

fn open(cx: &mut TestAppContext, calls: bool) -> support::TestApp {
    let app = support::open(cx, data(calls));
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "lookout.get" => json!({"lookout": lookouts(calls)[0]["lookout"],
                        "sightings": [
                            {"id": "si_2", "title": "图片慢", "state": "quiet", "why": "自己好了",
                                "seenAt": "2027-01-01T00:00:00Z"}]}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app
}

fn page() -> Route {
    Route::Lookout {
        id: "lo_0a1b2c3d".into(),
    }
}

fn click(app: &support::TestApp, id: &'static str, cx: &mut TestAppContext) {
    app.window(cx, |w, cx| w.click(id, cx));
    cx.run_until_parked();
}

fn last(app: &support::TestApp, method: &str, cx: &mut TestAppContext) -> Option<Value> {
    let calls = app.calls(cx).into_iter().rev();
    let mut calls = calls.filter(|c| c.method == method);
    calls.next().map(|c| c.params)
}

#[gpui_kit::test]
fn the_group_is_there_once_something_is_watched(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    app.window(cx, |w, _| assert!(w.try_find("lookouts").is_none()));
    app.set_data(cx, data(false));
    app.window(cx, |w, _| assert!(w.try_find("lookouts").is_some()));
}

#[gpui_kit::test]
fn the_switch_turns_it_off_and_stays_on_the_page(cx: &mut TestAppContext) {
    let app = open(cx, false);
    click(&app, "sidebar-switch-lo_0a1b2c3d", cx);
    let sent = last(&app, "lookout.set", cx);
    assert_eq!(sent, Some(json!({"id": "lo_0a1b2c3d", "on": false})));
    assert_eq!(app.route(cx), Route::Home);
    click(&app, "sidebar-switch-lo_1a1b2c3d", cx);
    let sent = last(&app, "lookout.set", cx);
    assert_eq!(sent, Some(json!({"id": "lo_1a1b2c3d", "on": true})));
    click(&app, "lookout-lo_0a1b2c3d", cx);
    assert_eq!(app.route(cx), page());
}

#[gpui_kit::test]
fn the_page_says_how_it_stands_and_takes_a_new_rule(cx: &mut TestAppContext) {
    let app = open(cx, false);
    app.go(cx, page());
    app.window(cx, |w, _| {
        assert_eq!(w.find("lookout-stands").label(), Some("开着，现在没事"));
    });
    click(&app, "lookout-rule", cx);
    app.window(cx, |w, cx| w.input("。测试不算", cx));
    click(&app, "lookout-save", cx);
    let sent = last(&app, "lookout.set", cx).unwrap();
    assert!(sent["callWhen"].as_str().unwrap().contains("测试不算"));
    app.window(cx, |w, _| assert!(w.try_find("lookout-save").is_none()));
    app.window(cx, |w, cx| w.hover("seen-0", cx));
    click(&app, "teach-0", cx);
    let sent = last(&app, "lookout.teach", cx);
    assert_eq!(sent, Some(json!({"sighting": "si_2", "as": "call"})));
}

#[gpui_kit::test]
fn the_job_goes_to_quoll_and_the_card_goes(cx: &mut TestAppContext) {
    let app = open(cx, true);
    app.go(cx, page());
    app.window(cx, |w, _| {
        assert!(w.try_find("lookout-card-a_1").is_some());
    });
    click(&app, "lookout-do-0", cx);
    assert_eq!(app.route(cx), Route::Home);
    assert_eq!(last(&app, "ask.dismiss", cx), Some(json!({"id": "a_1"})));
    let said = last(&app, "captain.send", cx).unwrap().to_string();
    assert!(said.contains("Revert #482"), "{said}");
    app.go(cx, page());
    app.window(cx, |w, _| {
        assert!(w.try_find("lookout-card-a_1").is_none());
    });
}

#[gpui_kit::test]
fn deleting_asks_once_more(cx: &mut TestAppContext) {
    let app = open(cx, false);
    app.go(cx, page());
    click(&app, "lookout-remove", cx);
    assert_eq!(last(&app, "lookout.remove", cx), None);
    click(&app, "lookout-remove", cx);
    assert!(last(&app, "lookout.remove", cx).is_some());
    assert_eq!(app.route(cx), Route::Home);
}

#[gpui_kit::test]
fn plus_begins_the_sentence(cx: &mut TestAppContext) {
    let app = open(cx, false);
    click(&app, "lookout-new", cx);
    app.window(cx, |w, cx| w.input("事故页", cx));
    app.window(cx, |w, cx| w.press("enter", cx));
    let said = last(&app, "captain.send", cx).unwrap().to_string();
    assert!(said.contains("帮我看着 事故页"), "{said}");
}

#[gpui_kit::test]
fn what_quoll_adds_in_the_chat_has_its_switch_there(cx: &mut TestAppContext) {
    let app = support::open(cx, data(false));
    let body = "在看着了：[线上事故](captain://lookout/lo_0a1b2c3d)。";
    let page_of_chat = json!({"nextCursor": null, "items": [{"id": "m_1", "runId": "r_1",
        "turnId": "t", "origin": "user", "kind": "assistant_text", "body": body, "ok": null,
        "createdAt": "2026-12-22T00:00:00Z"}]});
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(if m == "captain.history" {
                    page_of_chat.clone()
                } else {
                    json!({"items": []})
                })
            });
            let mut d = s.data().clone();
            d.bumps.insert("captain".into(), 1);
            s.set_data(d, cx);
        });
    });
    cx.run_until_parked();
    click(&app, "chat-switch-0-lo_0a1b2c3d", cx);
    let sent = last(&app, "lookout.set", cx);
    assert_eq!(sent, Some(json!({"id": "lo_0a1b2c3d", "on": false})));
    assert_eq!(app.route(cx), Route::Home);
    click(&app, "chat-switch-0-card-lo_0a1b2c3d", cx);
    assert_eq!(app.route(cx), page());
}

/// The tray with two old cards, the second open.
fn open_at_an_old_card(cx: &mut TestAppContext) -> support::TestApp {
    let app = open(cx, false);
    let mut d = data(false);
    d.loose_asks = vec![old("a_7"), old("a_8")];
    app.set_data(cx, d);
    click(&app, "ask-a_8-head", cx);
    // It unfolds.
    support::wait(cx, 1000);
    app
}

fn old(id: &str) -> Ask {
    Ask {
        id: id.into(),
        kind: "question".into(),
        body: "哪个价目表？".into(),
        state: "open".into(),
        ..Ask::default()
    }
}

fn an_incident_comes(app: &support::TestApp, cx: &mut TestAppContext) {
    let mut d = data(true);
    d.loose_asks.extend([old("a_7"), old("a_8")]);
    app.set_data(cx, d);
    cx.run_until_parked();
}

/// A button pressed before had left the card under it open for good, and the next incident lay
/// folded over it (Mac mini 1/1).
#[gpui_kit::test]
fn an_incident_opens_over_the_card_the_person_was_left_at(cx: &mut TestAppContext) {
    let app = open_at_an_old_card(cx);
    an_incident_comes(&app, cx);
    app.window(cx, |w, _| {
        assert!(w.try_find("ask-a_1-gist").is_none(), "folded");
        assert!(w.try_find("ask-a_8-gist").is_some(), "the old one is open");
    });
}

#[gpui_kit::test]
fn an_answer_being_written_stays_open_when_an_incident_comes(cx: &mut TestAppContext) {
    let app = open_at_an_old_card(cx);
    click(&app, "ask-a_8-input", cx);
    app.window(cx, |w, cx| w.input("新的", cx));
    an_incident_comes(&app, cx);
    app.window(cx, |w, _| {
        assert!(w.try_find("ask-a_8-gist").is_none(), "its card closed");
        assert!(w.try_find("ask-a_1-gist").is_some());
    });
}

#[gpui_kit::test]
fn with_work_each_time_a_row_leads_to_its_task(cx: &mut TestAppContext) {
    let mut d = data(false);
    let task = d.nodes[0].id.clone();
    let then = "查原因，写下该怎么做";
    d.lookouts[0].lookout.then = Some(then.into());
    let mut shown = lookouts(false)[0]["lookout"].clone();
    shown["then"] = json!(then);
    let app = support::open(cx, d);
    let id = task.clone();
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "lookout.get" => json!({"lookout": shown, "sightings": [
                        {"id": "si_2", "key": "#7", "title": "付不了款", "state": "called", "taskId": id,
                            "url": "https://x.example/7", "seenAt": "2027-01-01T00:00:00Z"},
                        {"id": "si_1", "title": "图片慢", "state": "called", "earlier": true,
                            "seenAt": "2027-01-01T00:00:00Z"},
                        {"id": "si_0", "key": "#7", "title": "付不了款", "state": "called",
                            "seenAt": "2026-12-31T00:00:00Z", "overAt": "2026-12-31T01:00:00Z"}]}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app.go(cx, page());
    app.window(cx, |w, cx| {
        assert_eq!(w.find("lookout-rule").label(), Some(then));
        assert_eq!(w.find("lookout-stands").label(), Some("开着，1 件正在做"));
        let old = w.find("seen-1").label().unwrap().to_owned();
        assert!(old.contains("没有开始做"), "{old}");
        assert!(w.find("seen-0").label().unwrap().contains("又来了"));
        assert!(!w.find("seen-2").label().unwrap().contains("又来了"));
        w.hover("seen-0", cx);
        assert!(w.try_find("teach-0").is_none(), "the script decides");
    });
    click(&app, "lookout-rule", cx);
    app.window(cx, |w, cx| w.input("。不要改代码", cx));
    click(&app, "lookout-save", cx);
    let sent = last(&app, "lookout.set", cx).unwrap();
    assert!(sent["then"].as_str().unwrap().contains("不要改代码"));
    click(&app, "seen-0-title", cx);
    assert!(matches!(app.route(cx), Route::Task { id, .. } if id == task));
}

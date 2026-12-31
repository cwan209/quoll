//! Going back to an old day of the chat, and to the newest message again (Luke 12/31).

#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used)]

mod support;

use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

/// Rows of the chat: a message in every tenth, tool calls between them, a hundred rows a day.
const ROWS: usize = 3000;

fn row(n: usize) -> Value {
    let kind = match n % 20 {
        0 => "user_text",
        10 => "assistant_text",
        _ => "tool_call",
    };
    // At noon, so that the day is the same in most time zones.
    let at = jiff::civil::date(2026, 11, 1)
        .at(12, 0, 0, 0)
        .checked_add(jiff::Span::new().days(i64::try_from(n / 100).expect("small")))
        .expect("a day");
    json!({"id": format!("m_{n:04}"), "runId": "r_1", "turnId": format!("t_{}", n / 20),
        "origin": "user", "kind": kind, "body": format!("Row {n}."), "ok": null,
        "createdAt": format!("{at}Z")})
}

fn number(id: &Value) -> usize {
    id.as_str().expect("an id")[2..].parse().expect("a number")
}

/// Answers as the daemon does for a chat of [`ROWS`] rows.
fn chat(app: &support::TestApp, cx: &mut TestAppContext) {
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, p| {
                let limit = p["limit"]
                    .as_u64()
                    .map_or(200, |n| usize::try_from(n).expect("small"));
                Ok(match m {
                    "captain.history" => {
                        let end = p.get("cursor").map_or(ROWS, number);
                        let start = end.saturating_sub(limit);
                        let items: Vec<_> = (start..end).map(row).collect();
                        let cursor = (start > 0).then(|| format!("m_{start:04}"));
                        json!({"items": items, "nextCursor": cursor})
                    }
                    "captain.since" => {
                        let start = number(&p["id"]);
                        let end = (start + limit).min(ROWS);
                        let items: Vec<_> = (start..end).map(row).collect();
                        json!({"items": items, "more": end < ROWS})
                    }
                    "captain.days" => {
                        let day = |n: usize| {
                            let day =
                                row(n)["createdAt"].as_str().expect("a time")[..10].to_owned();
                            json!({"day": day, "id": format!("m_{n:04}")})
                        };
                        // Nothing was said on the second day.
                        let days = (0..ROWS).step_by(100).filter(|n| *n != 100);
                        json!({"items": days.map(day).collect::<Vec<_>>()})
                    }
                    _ => json!({}),
                })
            });
            let mut d = s.data().clone();
            d.bumps.insert("captain".into(), 1);
            s.set_data(d, cx);
        });
    });
    cx.run_until_parked();
}

/// The words of the messages in view, from the top.
fn words(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<String> {
    app.window(cx, |w, _| {
        let chat = w.find("captain-chat").bounds();
        (0..400)
            .filter_map(|i| {
                let message = w.try_find(format!("captain-msg-{i}"))?;
                let (at, end) = (message.bounds().origin.y, chat.origin.y + chat.size.height);
                let seen = at >= chat.origin.y && at < end;
                message.label().filter(|_| seen).map(str::to_owned)
            })
            .collect()
    })
}

fn scroll(app: &support::TestApp, cx: &mut TestAppContext, dy: f32) {
    let at = app.window(cx, |w, _| w.find("captain-chat").bounds().center());
    let ev = gpui_kit::ScrollEvent {
        position: at,
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(dy))),
        ..gpui_kit::ScrollEvent::default()
    };
    app.window(cx, |window, cx| {
        window.dispatch_event(gpui_kit::PlatformInput::Scroll(ev), cx);
    });
    cx.run_until_parked();
}

fn click(app: &support::TestApp, cx: &mut TestAppContext, id: &str) {
    let id = gpui_kit::SharedString::from(id.to_owned());
    app.window(cx, |w, cx| w.click(id, cx));
    support::wait(cx, 300);
}

/// From the newest day (30 November) to `day` of the same month, over its calendar.
fn go(app: &support::TestApp, cx: &mut TestAppContext, day: &str) {
    scroll(app, cx, 400.);
    let line = app.window(cx, |w, _| {
        (1..31)
            .map(|d| format!("captain-day-2026-11-{d:02}"))
            .find(|id| w.try_find(id.clone()).is_some())
    });
    click(app, cx, &line.expect("a day's line in view"));
    // Both are in the calendar's second row, which begins with Monday the 2nd.
    click(app, cx, &format!("calendar-2026-11-{day}-0-1"));
}

#[gpui_kit::test]
fn a_day_picked_in_the_calendar_shows_its_first_message(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    go(&app, cx, "05");
    assert_eq!(words(&app, cx)[0], "你：Row 400.");
    let shown = app.window(cx, |w, _| w.try_find("captain-calendar").is_some());
    assert!(!shown, "the calendar has closed");

    // It reads on at the end by itself and stays where the person is, up to the newest message.
    let mut seen = Vec::new();
    for _ in 0..1000 {
        let now = words(&app, cx);
        for w in &now {
            if !seen.contains(w) {
                seen.push(w.clone());
            }
        }
        if seen.last().is_some_and(|w| w.ends_with("Row 2990.")) {
            break;
        }
        scroll(&app, cx, -300.);
    }
    let all: Vec<_> = (400..ROWS)
        .step_by(10)
        .map(|n| format!("Row {n}."))
        .collect();
    let seen: Vec<_> = seen
        .iter()
        .filter_map(|w| Some(w.split_once('：')?.1.to_owned()))
        .collect();
    assert_eq!(seen, all, "every message came by, in order");
}

#[gpui_kit::test]
fn one_click_goes_back_to_the_newest_message(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    go(&app, cx, "05");
    app.window(cx, |w, cx| {
        let list = gpui_kit::ElementId::from("captain-list");
        w.click((list, "jump-to-latest"), cx);
    });
    cx.run_until_parked();
    let now = words(&app, cx);
    assert_eq!(now.last().map(String::as_str), Some("Quoll：Row 2990."));
}

#[gpui_kit::test]
fn a_day_without_talk_cannot_be_picked(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    go(&app, cx, "02");
    let shown = app.window(cx, |w, _| w.try_find("captain-calendar").is_some());
    assert!(shown, "still choosing");
    // Esc closes the calendar and takes no message back.
    app.window(cx, |w, cx| w.press("escape", cx));
    support::wait(cx, 300);
    let shown = app.window(cx, |w, _| w.try_find("captain-calendar").is_some());
    assert!(!shown);
    let recalled = app.calls(cx).iter().any(|c| c.method == "captain.recall");
    assert!(!recalled);
}

#[gpui_kit::test]
fn what_the_person_sends_from_an_old_day_shows_at_the_newest(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    go(&app, cx, "05");
    app.window(cx, |w, cx| w.input("still there?", cx));
    app.window(cx, |w, cx| w.press("enter", cx));
    cx.run_until_parked();
    let now = words(&app, cx);
    assert_eq!(now.last().map(String::as_str), Some("你：still there?"));
}

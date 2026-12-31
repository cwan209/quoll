//! ⌘F over the whole chat, and the way to it from ⌘K (Luke 12/31).

#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used)]

mod support;

use captain_desktop::app::routes::Route;
use captain_desktop::app::shell::KEYS;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

/// Messages of the chat; every 300th from the 100th on is about a kiwi.
const MESSAGES: usize = 1500;

fn row(n: usize) -> Value {
    let body = match n {
        1300 => "One more KIWI, at the end of a long answer.".to_owned(),
        n if n % 300 == 100 => format!("Kiwi number {n}."),
        n => format!("Message {n}."),
    };
    let kind = ["user_text", "assistant_text"][n % 2];
    json!({"id": format!("m_{n:04}"), "runId": "r_1", "turnId": format!("t_{}", n / 2),
        "origin": "user", "kind": kind, "body": body, "ok": null,
        "createdAt": "2026-11-05T12:00:00Z"})
}

fn number(id: &Value) -> usize {
    id.as_str().expect("an id")[2..].parse().expect("a number")
}

/// Answers as the daemon does.
fn chat(app: &support::TestApp, cx: &mut TestAppContext) {
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, p| {
                let limit = p["limit"].as_u64().unwrap_or(200);
                let limit = usize::try_from(limit).expect("small");
                Ok(match m {
                    "captain.history" => {
                        let end = p.get("cursor").map_or(MESSAGES, number);
                        let start = end.saturating_sub(limit);
                        let items: Vec<_> = (start..end).map(row).collect();
                        let cursor = (start > 0).then(|| format!("m_{start:04}"));
                        json!({"items": items, "nextCursor": cursor})
                    }
                    "captain.since" => {
                        let start = number(&p["id"]);
                        let end = (start + limit).min(MESSAGES);
                        let items: Vec<_> = (start..end).map(row).collect();
                        json!({"items": items, "more": end < MESSAGES})
                    }
                    "captain.find" => {
                        let words = p["text"].as_str().expect("words").to_lowercase();
                        let holds = |r: &Value| {
                            let body = r["body"].as_str().expect("a body");
                            body.to_lowercase().contains(&words)
                        };
                        // Whole turns: one that does not hold the words comes with one that does.
                        let turn = |n: usize| [row(n - n % 2), row(n - n % 2 + 1)];
                        let items = (0..MESSAGES)
                            .step_by(2)
                            .map(turn)
                            .filter(|t| t.iter().any(holds));
                        json!({"items": items.flatten().collect::<Vec<_>>(), "more": false})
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
        (0..=MESSAGES)
            .filter_map(|i| {
                let message = w.try_find(format!("captain-msg-{i}"))?;
                let (at, end) = (message.bounds().origin.y, chat.origin.y + chat.size.height);
                let seen = at >= chat.origin.y && at < end;
                message.label().filter(|_| seen).map(str::to_owned)
            })
            .collect()
    })
}

fn press(app: &support::TestApp, cx: &mut TestAppContext, key: &str) {
    app.window(cx, |w, cx| w.press(key, cx));
    support::wait(cx, 400);
}

fn write(app: &support::TestApp, cx: &mut TestAppContext, words: &str) {
    app.window(cx, |w, cx| w.input(words, cx));
    support::wait(cx, 400);
}

fn count(app: &support::TestApp, cx: &mut TestAppContext) -> Option<String> {
    app.window(cx, |w, _| {
        let count = w.try_find("captain-find-count")?;
        Some(count.label().unwrap_or_default().to_owned())
    })
}

fn on_screen(app: &support::TestApp, cx: &mut TestAppContext, what: &str) -> bool {
    words(app, cx).iter().any(|w| w.contains(what))
}

#[gpui_kit::test]
fn the_keys_find_words_in_the_whole_chat_from_the_newest_back(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    press(&app, cx, KEYS[6]);
    write(&app, cx, "kiwi");
    assert_eq!(count(&app, cx).as_deref(), Some("1/5"));
    assert!(on_screen(&app, cx, "One more KIWI"));

    press(&app, cx, "enter");
    assert_eq!(count(&app, cx).as_deref(), Some("2/5"));
    assert!(on_screen(&app, cx, "Kiwi number 1000."));
    press(&app, cx, "up");
    press(&app, cx, "up");
    press(&app, cx, "up");
    // The oldest: no further.
    press(&app, cx, "up");
    assert_eq!(count(&app, cx).as_deref(), Some("5/5"));
    assert!(on_screen(&app, cx, "Kiwi number 100."));
    press(&app, cx, "down");
    assert_eq!(count(&app, cx).as_deref(), Some("4/5"));
    assert!(on_screen(&app, cx, "Kiwi number 400."));

    // Esc closes the box, the chat stays, and the next words go to Quoll.
    press(&app, cx, "escape");
    assert_eq!(count(&app, cx), None);
    assert!(on_screen(&app, cx, "Kiwi number 400."));
    write(&app, cx, "tell me more");
    press(&app, cx, "enter");
    assert!(on_screen(&app, cx, "tell me more"));
}

#[gpui_kit::test]
fn words_nobody_wrote_say_so_and_leave_the_chat_alone(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    let before = words(&app, cx);
    press(&app, cx, KEYS[6]);
    write(&app, cx, "papaya");
    assert_eq!(count(&app, cx).as_deref(), Some("没找到"));
    assert_eq!(words(&app, cx), before);
}

#[gpui_kit::test]
fn the_search_for_tasks_leads_into_the_chat(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    chat(&app, cx);
    app.go(cx, Route::Settings);
    press(&app, cx, KEYS[1]);
    write(&app, cx, "kiwi");
    // The last line.
    press(&app, cx, "up");
    press(&app, cx, "enter");
    support::wait(cx, 600);
    assert_eq!(app.route(cx), Route::Home);
    assert_eq!(count(&app, cx).as_deref(), Some("1/5"));
    assert!(on_screen(&app, cx, "One more KIWI"));
    // The box has the keys.
    press(&app, cx, "enter");
    assert_eq!(count(&app, cx).as_deref(), Some("2/5"));
}

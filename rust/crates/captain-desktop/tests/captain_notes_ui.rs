//! Headless tests of notes on a picture of Quoll's chat: they wait above the message box and go with the
//! next message.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use captain_desktop::ui::diagram::annotate::notes;
use captain_desktop::ui::diagram::notes::Note;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;

const CHART: &str = "```mermaid\ngraph TD\n  A[借书] -->|两周后| B[还书]\n```";

fn home(cx: &mut TestAppContext) -> support::TestApp {
    let app = support::open_wide(cx, support::sample(), 1440.);
    let page = json!({"nextCursor": null, "items": [
        {"id": "m_1", "runId": "r_1", "turnId": "t_1", "origin": "user", "kind": "assistant_text",
            "body": CHART, "ok": null, "createdAt": "2026-12-22T00:00:00Z"}
    ]});
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(if m == "captain.history" {
                    page.clone()
                } else {
                    json!({})
                })
            });
            let mut d = s.data().clone();
            *d.bumps.entry("captain".into()).or_default() += 1;
            s.set_data(d, cx);
        });
    });
    cx.run_until_parked();
    app.window(cx, |_, _| ());
    app
}

fn settle(app: &support::TestApp, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    app.window(cx, |_, _| ());
    app.window(cx, |_, _| ());
}

fn write(app: &support::TestApp, words: &str, key: &str, cx: &mut TestAppContext) {
    app.window(cx, |w, cx| w.input(words, cx));
    app.window(cx, |w, cx| w.press(key, cx));
    settle(app, cx);
}

fn label(app: &support::TestApp, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
    app.window(cx, |w, _| {
        let found = w.try_find(id)?;
        Some(found.label().unwrap_or_default().to_owned())
    })
}

/// The text of every message sent.
fn sent(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<String> {
    app.calls(cx)
        .iter()
        .filter(|c| !matches!(c.method.as_str(), "captain.history" | "captain.recall"))
        .filter_map(|c| c.params["text"].as_str().map(str::to_owned))
        .collect()
}

#[gpui_kit::test]
fn a_waiting_note_goes_with_the_message_and_can_be_taken_off(cx: &mut TestAppContext) {
    let app = home(cx);
    for (what, words) in [("还书", "提醒一句"), ("借书", "先登记")] {
        let note = Note {
            about: "流程图「借书」".into(),
            what: what.into(),
            words: words.into(),
        };
        cx.update(|cx| {
            let all = notes(cx);
            all.update(cx, |n, cx| {
                n.put(note);
                cx.notify();
            });
        });
    }
    settle(&app, cx);
    assert_eq!(
        label(&app, "captain-note-1", cx).as_deref(),
        Some("借书 先登记")
    );
    app.window(cx, |w, cx| w.click("captain-note-remove-0", cx));
    settle(&app, cx);
    assert_eq!(label(&app, "captain-note-1", cx), None);
    app.window(cx, |w, cx| w.click("captain-input", cx));
    write(&app, "好了", "enter", cx);
    assert_eq!(
        sent(&app, cx),
        ["图上批注，流程图「借书」：\n1. **借书**：先登记\n\n好了"]
    );
    assert_eq!(label(&app, "captain-notes", cx), None);
}

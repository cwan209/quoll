//! Headless test of Quoll's list of PRs: what is new, the rest on a click.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

fn row(id: &str, kind: &str, body: &str) -> Value {
    json!({"id": id, "runId": "r_1", "turnId": id, "origin": "captain_say", "kind": kind,
        "body": body, "ok": null, "createdAt": "2099-01-01T00:00:00Z"})
}

fn history(app: &support::TestApp, rows: Vec<Value>, cx: &mut TestAppContext) {
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(if m == "captain.history" {
                    json!({"nextCursor": null, "items": rows.clone()})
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
}

#[gpui_kit::test]
fn the_list_of_prs_shows_what_is_new_and_the_rest_on_a_click(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    let old: Vec<String> = (1..9).map(|n| format!("- #{n} Old one")).collect();
    let old = old.join("\n");
    let list = row("m_1", "assistant_text", &format!("#9 can be merged\n{old}"));
    // The chat may be read between the list and the row that says it is one.
    history(&app, vec![list.clone()], cx);
    let height = |cx: &mut TestAppContext| {
        app.window(cx, |w, _| w.find("captain-words-0").bounds().size.height)
    };
    let whole = height(cx);
    let noted = row("m_2", "event", "pr-list m_1 -");
    history(&app, vec![list.clone(), noted.clone()], cx);
    let folded = height(cx);
    assert!(folded < whole / 4., "{folded:?} of {whole:?}");

    app.window(cx, |w, cx| w.click("captain-list-rest", cx));
    cx.run_until_parked();
    assert_eq!(height(cx), whole);
    // News of Quoll's leaves it open.
    let more = row("m_3", "assistant_text", "Anything else?");
    history(&app, vec![list, noted, more], cx);
    assert_eq!(height(cx), whole);
    app.window(cx, |w, cx| w.click("captain-list-rest", cx));
    cx.run_until_parked();
    assert_eq!(height(cx), folded);
}

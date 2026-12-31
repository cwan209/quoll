//! Headless tests of what the diff folds away: the lines of a file nobody changed.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::fmt::Write as _;

use captain_desktop::views::code::view::CodeView;
use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, TestAppContext, Window, WindowHandle, base::Root, px, size,
};
use serde_json::{Value, json};

/// Line 50 of 60 changed: the whole file, or the few lines around it.
fn patch(whole: bool) -> String {
    let mut out = String::from("--- a/src/a.rs\n+++ b/src/a.rs\n");
    let (from, to) = if whole { (1, 60) } else { (47, 53) };
    let n = to - from + 1;
    writeln!(out, "@@ -{from},{n} +{from},{n} @@").unwrap();
    for l in from..=to {
        if l == 50 {
            out.push_str("-old\n+new\n");
        } else {
            writeln!(out, " line {l}").unwrap();
        }
    }
    out
}

/// `line`: where a comment is, if there is one. `old`: a daemon that does not know `whole` yet.
fn open(
    cx: &mut TestAppContext,
    line: Option<u32>,
    old: bool,
) -> (support::TestApp, WindowHandle<Root>) {
    let app = support::open(cx, support::sample());
    let threads: Vec<Value> = line
        .map(|n| {
            json!({"id": "c_1", "field": "code", "state": "open", "quote": format!("line {n}"),
                "code": {"path": "src/a.rs", "side": "new", "line": n, "endLine": n},
                "comments": [{"author": "user", "body": "为什么"}]})
        })
        .into_iter()
        .collect();
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, params| {
                let whole = params["whole"] == true;
                Ok(match method {
                    "code.diff" if whole && old => {
                        return Err(CaptainError::new(ErrorCode::Validation, "whole: unknown"));
                    }
                    "code.diff" => json!({"taskId": "t_a", "view": "worktree", "base": null,
                        "head": null, "truncated": false, "note": null, "pending": [],
                        "overlaps": [], "patch": params["path"].as_str().map(|_| patch(whole)),
                        "files": [{"path": "src/a.rs", "oldPath": null, "status": "modified",
                            "additions": 1, "deletions": 1, "binary": false, "tasks": []}]}),
                    "comment.list" => json!({"threads": threads}),
                    _ => json!({}),
                })
            });
        });
    });
    let handle = cx.open_window(
        size(px(1200.), px(500.)),
        |window, cx: &mut Context<Root>| {
            let view = cx.new(|cx| CodeView::new("t_a", cx));
            Root::new(view, window, cx)
        },
    );
    cx.run_until_parked();
    with(cx, handle, |w, cx| w.click(("code-row", 0usize), cx));
    (app, handle)
}

fn with<R>(
    cx: &mut TestAppContext,
    h: WindowHandle<Root>,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(h.into(), |_, w, cx| {
            w.render_frame(cx);
            f(w, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

/// The fold over the change; the one under it starts at row 54.
fn is_folded(cx: &mut TestAppContext, h: WindowHandle<Root>) -> bool {
    with(cx, h, |w, _| w.try_find(("expand", 0usize)).is_some())
}

#[gpui_kit::test]
fn unchanged_lines_are_folded_and_one_button_shows_the_whole_file(cx: &mut TestAppContext) {
    let (_app, h) = open(cx, None, false);
    assert!(is_folded(cx, h));
    with(cx, h, |w, cx| w.click("code-unfold-t_a/src/a.rs", cx));
    assert!(!is_folded(cx, h));
    with(cx, h, |w, cx| w.click("code-unfold-t_a/src/a.rs", cx));
    assert!(is_folded(cx, h));
    // A part of it: the lines right over the change, the rest stays away.
    with(cx, h, |w, cx| w.click(("expand-up", 0usize), cx));
    assert!(is_folded(cx, h));
    with(cx, h, |w, cx| w.click(("expand", 0usize), cx));
    assert!(!is_folded(cx, h));
}

#[gpui_kit::test]
fn a_comment_is_never_folded_away(cx: &mut TestAppContext) {
    let (_app, h) = open(cx, Some(40), false);
    assert!(!is_folded(cx, h));
    with(cx, h, |w, cx| {
        let up = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-700.)));
        w.scroll("code-diff", up, cx);
    });
    with(cx, h, |w, _| {
        assert!(w.try_find("code-note-thread:c_1").is_some());
    });
    // Folded by hand it is still there.
    with(cx, h, |w, cx| w.click("code-unfold-t_a/src/a.rs", cx));
    with(cx, h, |w, cx| w.click("code-unfold-t_a/src/a.rs", cx));
    assert!(!is_folded(cx, h));
}

#[gpui_kit::test]
fn a_daemon_from_before_still_gives_its_usual_diff(cx: &mut TestAppContext) {
    let (app, h) = open(cx, None, true);
    with(cx, h, |w, _| {
        assert!(w.try_find("code-diff").is_some());
        assert!(
            w.try_find("code-unfold-t_a/src/a.rs").is_none(),
            "nothing to unfold"
        );
    });
    let asked = app.calls(cx).iter().any(|c| {
        c.method == "code.diff" && c.params == json!({"taskId": "t_a", "path": "src/a.rs"})
    });
    assert!(asked);
}

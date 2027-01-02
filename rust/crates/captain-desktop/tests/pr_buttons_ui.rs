//! Merge and Ready for review on the PRs of the task page (Luke 12/24).
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use captain_desktop::app::routes::{Route, TaskTab};
use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/shop/pull/7";

fn result() -> Route {
    Route::Task {
        id: "t_root".into(),
        tab: TaskTab::Result,
    }
}

/// The task's result page with one PR, a `draft` or ready and green. GitHub does what is asked of it, or
/// `refuses`.
fn open(cx: &mut TestAppContext, draft: bool, refuses: bool) -> support::TestApp {
    let app = support::open_wide(cx, support::sample(), 1280.);
    let status = Rc::new(RefCell::new(
        json!({"state": "OPEN", "draft": draft, "checks": "SUCCESS",
        "review": null, "mergeable": "MERGEABLE", "headSha": "abc123"}),
    ));
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| match method {
                "task.prs" => Ok(
                    json!({"failed": [], "items": [{"taskId": "t_root", "url": URL,
                    "key": "acme/shop#7", "title": "Rewrite sign-in",
                    "status": *status.borrow(), "sourceState": "ok",
                    "doing": {"state": "none", "about": null}}]}),
                ),
                "code.diff" => Ok(json!({"taskId": "t_root", "view": "branch",
                    "files": [{"path": "src/voucher.ts", "status": "modified"}],
                    "choices": [
                        {"taskId": "t_a", "path": "src/voucher.ts", "line": 31,
                         "text": "const ends = null;", "what": "券不过期", "instead": "一年后过期"},
                        {"taskId": "t_a", "path": "gone.ts", "line": 1, "text": "x",
                         "what": "taken back since", "instead": ""}]})),
                "task.mergePr" | "task.readyPr" if refuses => Err(CaptainError::new(
                    ErrorCode::Conflict,
                    "GitHub refused: not allowed",
                )),
                "task.mergePr" => {
                    status.borrow_mut()["state"] = json!("MERGED");
                    Ok(json!({"merged": true, "how": "squash"}))
                }
                "task.readyPr" => {
                    status.borrow_mut()["draft"] = json!(false);
                    Ok(json!({"url": URL}))
                }
                _ => Ok(json!({"items": []})),
            });
        });
    });
    app.go(cx, result());
    app
}

fn sent(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<(String, Value)> {
    let calls = app.calls(cx).into_iter();
    calls
        .filter(|c| c.method.ends_with("Pr"))
        .map(|c| (c.method, c.params))
        .collect()
}

fn label(app: &support::TestApp, cx: &mut TestAppContext, id: &'static str) -> String {
    app.window(cx, |w, _| {
        let found = w.try_find(id).and_then(|e| e.label().map(str::to_owned));
        found.unwrap_or_default()
    })
}

fn there(app: &support::TestApp, cx: &mut TestAppContext, id: &'static str) -> bool {
    app.window(cx, |w, _| w.try_find(id).is_some())
}

#[gpui_kit::test]
fn a_merge_takes_a_second_press(cx: &mut TestAppContext) {
    let app = open(cx, false, false);
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    app.window(cx, |w, cx| w.click("pr-no-0", cx));
    assert!(there(&app, cx, "pr-merge-0"));
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    assert_eq!(sent(&app, cx), []);
    app.window(cx, |w, cx| w.click("pr-sure-0", cx));
    let params = json!({"id": "t_root", "url": URL, "headSha": "abc123"});
    assert_eq!(sent(&app, cx), [("task.mergePr".to_owned(), params)]);
    let row = label(&app, cx, "pr-row-0");
    assert!(row.starts_with("已合并 · #7 Rewrite sign-in"), "{row}");
    assert!(!there(&app, cx, "pr-merge-0"));
}

/// Pressed once at one commit and once at the next, it would merge what the person never saw.
#[gpui_kit::test]
fn a_commit_pushed_after_the_first_press_is_asked_about_again(cx: &mut TestAppContext) {
    let app = support::open_wide(cx, support::sample(), 1280.);
    let sha = Rc::new(RefCell::new("abc123"));
    let now = sha.clone();
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| match method {
                "task.prs" => Ok(
                    json!({"failed": [], "items": [{"taskId": "t_root", "url": URL,
                    "key": "acme/shop#7", "title": "Rewrite sign-in",
                    "status": {"state": "OPEN", "draft": false, "checks": "SUCCESS",
                        "review": null, "mergeable": "MERGEABLE", "headSha": *now.borrow()},
                    "sourceState": "ok", "doing": {"state": "none", "about": null}}]}),
                ),
                _ => Ok(json!({"items": []})),
            });
        });
    });
    app.go(cx, result());
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    assert!(there(&app, cx, "pr-sure-0"));
    *sha.borrow_mut() = "def456";
    let mut data = support::sample();
    data.connects += 1;
    app.set_data(cx, data);
    assert!(!there(&app, cx, "pr-sure-0"));
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    app.window(cx, |w, cx| w.click("pr-sure-0", cx));
    assert_eq!(sent(&app, cx)[0].1["headSha"], "def456");
}

#[gpui_kit::test]
fn a_draft_is_marked_ready_and_can_then_be_merged(cx: &mut TestAppContext) {
    let app = open(cx, true, false);
    assert!(!there(&app, cx, "pr-merge-0"));
    app.window(cx, |w, cx| w.click("pr-ready-0", cx));
    let params = json!({"id": "t_root", "url": URL});
    assert_eq!(sent(&app, cx), [("task.readyPr".to_owned(), params)]);
    assert!(there(&app, cx, "pr-merge-0"));
}

#[gpui_kit::test]
fn what_github_refuses_is_said_and_can_be_tried_again(cx: &mut TestAppContext) {
    let app = open(cx, false, true);
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    app.window(cx, |w, cx| w.click("pr-sure-0", cx));
    let said = label(&app, cx, "strip-words");
    assert!(said.contains("not allowed"), "{said}");
    assert!(there(&app, cx, "pr-merge-0"));
}

/// What its agent decided by itself stood only on the code page, which a merge from here passes by.
#[gpui_kit::test]
fn before_a_merge_it_says_what_was_decided_without_the_person(cx: &mut TestAppContext) {
    let app = open(cx, false, false);
    assert!(!there(&app, cx, "pr-decided"));
    app.window(cx, |w, cx| w.click("pr-merge-0", cx));
    let row = label(&app, cx, "pr-decided-row-0");
    assert_eq!(row, "券不过期，在 voucher.ts:31");
    assert!(!there(&app, cx, "pr-decided-row-1"));
    app.window(cx, |w, cx| w.click("pr-decided-change-0", cx));
    assert!(there(&app, cx, "pr-merge-0"), "no merge of what changes");
    assert!(!there(&app, cx, "pr-decided"));
    assert_eq!(sent(&app, cx), []);
    let calls = app.calls(cx);
    let wish = calls.iter().find(|c| c.method == "comment.review").unwrap();
    assert_eq!(wish.params["taskId"], "t_a");
    let comment = &wish.params["comments"][0];
    assert_eq!(comment["body"], "改成：一年后过期");
    assert_eq!(
        (&comment["line"], &comment["side"]),
        (&json!(31), &json!("new"))
    );
}

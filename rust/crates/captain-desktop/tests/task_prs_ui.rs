//! The PRs of a task: on its result page and in the list beside the sidebar, what waits on the person
//! first, and its buttons. What the sidebar's line says is tested where it is made.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::Cell;
use std::rc::Rc;

use captain_desktop::app::routes::{Route, TaskTab};
use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

fn pr(n: u32, task: &str, status: &Value) -> Value {
    json!({"taskId": task, "url": format!("https://github.com/o/r/pull/{n}"),
        "key": format!("o/r#{n}"), "title": format!("PR {n}"), "status": status,
        "polledAt": null, "sourceState": null, "sourceError": null,
        "doing": {"state": "none", "about": null, "runId": null, "askId": null}})
}

fn state(state: &str) -> Value {
    json!({"state": state, "draft": false, "checks": "SUCCESS", "review": null,
        "mergeable": "MERGEABLE", "headSha": "a"})
}

fn result() -> Route {
    Route::Task {
        id: "t_root".into(),
        tab: TaskTab::Result,
    }
}

/// The app on the task's result page, with `prs` as what `task.prs` answers.
fn open(cx: &mut TestAppContext, prs: Value, width: f32) -> support::TestApp {
    let app = support::open_wide(cx, support::sample(), width);
    answer(&app, cx, prs);
    app.go(cx, result());
    app
}

fn answer(app: &support::TestApp, cx: &mut TestAppContext, prs: Value) {
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "task.prs" => prs.clone(),
                    _ => json!({"items": []}),
                })
            });
        });
    });
}

fn label(app: &support::TestApp, cx: &mut TestAppContext, id: &'static str) -> Option<String> {
    app.window(cx, |w, _| {
        w.try_find(id).and_then(|e| e.label().map(str::to_owned))
    })
}

/// The list was across every tab until the sidebar got its line (Luke 12/29).
#[gpui_kit::test]
fn the_result_page_has_the_prs_and_the_rest_unfolds(cx: &mut TestAppContext) {
    let items: Vec<Value> = (1..=5)
        .map(|n| pr(n, "t_root", &state(if n > 3 { "MERGED" } else { "OPEN" })))
        .collect();
    let app = open(cx, json!({"items": items, "failed": []}), 1280.);
    for tab in ["tab-work", "tab-plan", "tab-code"] {
        app.window(cx, |w, cx| w.click(tab, cx));
        assert_eq!(label(&app, cx, "pr-row-0"), None, "{tab}");
    }
    app.window(cx, |w, cx| w.click("tab-result", cx));
    assert_eq!(
        label(&app, cx, "pr-row-0").as_deref(),
        Some("开着 · #1 PR 1 · o/r · CI 过了 · 没有冲突"),
    );
    app.window(cx, |w, cx| {
        assert!(w.try_find("pr-row-3").is_none());
        w.click("pr-more", cx);
    });
    app.window(cx, |w, _| assert!(w.try_find("pr-row-4").is_some()));
}

/// Opens the list beside the line under the main task.
fn beside(cx: &mut TestAppContext, prs: Value) -> support::TestApp {
    let app = support::open_wide(cx, support::sample(), 1280.);
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                let mut all = prs.clone();
                all["rootId"] = json!("t_root");
                Ok(match method {
                    "task.prs" => prs.clone(),
                    "task.allPrs" => json!({"trees": [all]}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    support::wait(cx, 2100);
    let mut data = support::sample();
    data.bumps.insert("source".into(), 1);
    app.set_data(cx, data);
    app.go(cx, Route::Home);
    app.window(cx, |w, cx| w.click("task-prs-t_root", cx));
    app
}

#[gpui_kit::test]
fn the_line_in_the_sidebar_opens_the_whole_list_and_closes_it(cx: &mut TestAppContext) {
    let items: Vec<Value> = (1..=5)
        .map(|n| pr(n, "t_root", &state(if n > 3 { "MERGED" } else { "OPEN" })))
        .collect();
    let app = beside(cx, json!({"items": items, "failed": []}));
    let there = |cx: &mut TestAppContext| label(&app, cx, "sidebar-prs").is_some();
    // The press is not the row's, which goes to the task.
    assert_eq!(app.route(cx), Route::Home);
    app.window(cx, |w, _| {
        assert!(w.find("sidebar-prs").bounds().left() > w.find("task-t_root").bounds().right());
        assert!(w.try_find("pr-row-4").is_some() && w.try_find("pr-more").is_none());
    });
    app.window(cx, |w, cx| w.click("task-prs-t_root", cx));
    assert!(!there(cx), "the same line closes it");
    app.window(cx, |w, cx| w.click("task-prs-t_root", cx));
    assert!(there(cx));
    app.window(cx, |w, cx| w.press("escape", cx));
    assert!(!there(cx));
    app.window(cx, |w, cx| w.click("task-prs-t_root", cx));
    app.window(cx, |w, cx| w.click("pr-open-0", cx));
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/o/r/pull/1")
    );
    app.window(cx, |w, cx| w.click("task-t_root", cx));
    assert!(!there(cx));
    assert_ne!(app.route(cx), Route::Home);
}

/// The card stays on the task's page, and the list says where to go.
#[gpui_kit::test]
fn a_failure_in_the_list_leads_to_its_task(cx: &mut TestAppContext) {
    let failed = json!([{"taskId": "t_root", "askId": "a_1", "step": "push",
        "branch": "captain/t_root", "reason": "remote: denied"}]);
    let app = beside(cx, json!({"items": [], "failed": failed}));
    assert_eq!(
        label(&app, cx, "task-prs-t_root").as_deref(),
        Some("没推上去")
    );
    app.window(cx, |w, cx| w.click("pr-handle-0", cx));
    assert_eq!(app.route(cx), Route::task("t_root"));
    assert!(label(&app, cx, "sidebar-prs").is_none());
}

#[gpui_kit::test]
fn a_task_without_prs_has_no_strip_until_one_comes(cx: &mut TestAppContext) {
    let app = open(cx, json!({"items": [], "failed": []}), 1280.);
    app.window(cx, |w, _| assert!(w.try_find("pr-strip").is_none()));
    answer(
        &app,
        cx,
        json!({"items": [pr(7, "t_root", &state("OPEN"))], "failed": []}),
    );
    let mut data = support::sample();
    data.bumps.insert("source".into(), 1);
    app.set_data(cx, data);
    app.window(cx, |w, _| assert!(w.try_find("pr-row-0").is_some()));
}

#[gpui_kit::test]
fn a_failure_whose_card_is_closed_is_tried_again_from_its_row(cx: &mut TestAppContext) {
    let failed = json!([{"taskId": "t_root", "askId": "a_gone", "step": "push",
        "branch": "captain/t_root", "reason": "remote: denied"}]);
    let app = open(
        cx,
        json!({"items": [pr(7, "t_root", &state("OPEN"))], "failed": failed}),
        1280.,
    );
    assert_eq!(
        label(&app, cx, "pr-row-0").as_deref(),
        Some("没推上去 · 重写登录流程 · denied · Quoll 会自己再试"),
    );
    app.window(cx, |w, cx| w.click("pr-again-0", cx));
    let calls = app.calls(cx).into_iter();
    let sent: Vec<Value> = calls
        .filter(|c| c.method == "task.openPr")
        .map(|c| c.params)
        .collect();
    assert_eq!(sent, [json!({"id": "t_root"})]);
    app.window(cx, |w, cx| w.click("pr-open-1", cx));
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/o/r/pull/7")
    );
}

fn methods(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<String> {
    let calls = app.calls(cx).into_iter();
    calls
        .filter(|c| c.method.starts_with("source."))
        .map(|c| c.method)
        .collect()
}

#[gpui_kit::test]
fn an_unread_pr_is_looked_for_when_the_page_opens(cx: &mut TestAppContext) {
    let unread = json!({"items": [pr(7, "t_root", &Value::Null)], "failed": []});
    let app = open(cx, unread, 1280.);
    // No source reads the person's PRs here, so the desktop's own follows it. Once, not in a loop.
    let looked = ["source.list", "source.list", "source.add", "source.poll"];
    assert_eq!(methods(&app, cx), looked);
    app.window(cx, |w, cx| w.click("pr-refresh-0", cx));
    assert_eq!(methods(&app, cx), [looked, looked].concat());
}

#[gpui_kit::test]
fn a_look_reads_with_the_persons_own_source_and_says_what_stopped_it(cx: &mut TestAppContext) {
    let app = support::open_wide(cx, support::sample(), 1280.);
    let set = |signed_in: bool, cx: &mut TestAppContext| {
        let polled = Cell::new(false);
        cx.update(|cx| {
            app.store.update(cx, |s, _| {
                s.answer_with(move |method, _| match method {
                    "source.list" => Ok(json!({"items": [
                        {"name": "gh-mine", "kind": "github-pr", "enabled": true, "config": {}}]})),
                    "source.poll" if !signed_in => Err(CaptainError::new(
                        ErrorCode::Internal,
                        "gh api graphql failed (4): please run: gh auth login",
                    )),
                    "source.poll" => {
                        polled.set(true);
                        Ok(json!({}))
                    }
                    "task.prs" => {
                        let s = if polled.get() {
                            state("OPEN")
                        } else {
                            Value::Null
                        };
                        Ok(json!({"items": [pr(7, "t_root", &s)], "failed": []}))
                    }
                    _ => Ok(json!({"items": []})),
                });
            });
        });
    };
    set(false, cx);
    app.go(cx, result());
    let said = label(&app, cx, "pr-row-0").unwrap();
    assert!(
        said.starts_with("读不到") && said.contains("gh auth login"),
        "{said}"
    );
    set(true, cx);
    app.window(cx, |w, cx| w.click("pr-refresh-0", cx));
    let said = label(&app, cx, "pr-row-0").unwrap();
    assert!(said.starts_with("开着 · #7 PR 7"), "{said}");
    assert!(!methods(&app, cx).contains(&"source.add".to_owned()));
}

#[gpui_kit::test]
fn a_pr_that_could_not_be_read_is_read_again_on_a_press(cx: &mut TestAppContext) {
    let app = support::open_wide(cx, support::sample(), 1280.);
    let mut failed = pr(7, "t_root", &Value::Null);
    failed["sourceError"] = json!("gh: no network");
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    // Followed since the first look, by the desktop's own source alone.
                    "source.list" => json!({"items": [{"name": "desktop-prs", "kind": "github-pr",
                        "enabled": true, "config": {"mine": false, "prs": ["o/r#7"]}}]}),
                    "task.prs" => json!({"items": [failed], "failed": []}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app.go(cx, result());
    let before = methods(&app, cx).len();
    app.window(cx, |w, cx| w.click("pr-refresh-0", cx));
    assert_eq!(methods(&app, cx)[before..], ["source.list", "source.poll"]);
}

#[gpui_kit::test]
fn a_narrow_window_keeps_the_button_in_sight(cx: &mut TestAppContext) {
    let mut one = pr(7, "t_root", &state("OPEN"));
    one["title"] = json!("一个很长很长的标题".repeat(12));
    one["doing"] = json!({"state": "working", "about": "ci", "runId": null, "askId": null});
    let app = open(cx, json!({"items": [one], "failed": []}), 800.);
    let clicked = Rc::new(Cell::new(false));
    app.window(cx, |w, cx| {
        let right = w.find("pr-open-0").bounds().right();
        clicked.set(right <= w.viewport_size().width);
        w.click("pr-open-0", cx);
    });
    assert!(clicked.get() && cx.opened_url().is_some());
}

#[gpui_kit::test]
fn why_a_push_failed_is_cut_short_and_not_left_out(cx: &mut TestAppContext) {
    let failed = json!([{"taskId": "t_root", "askId": "a_gone", "step": "push", "branch": "b",
        "reason": "remote: denied by a rule that takes a whole line to explain ".repeat(6)}]);
    let app = open(cx, json!({"items": [], "failed": failed}), 1000.);
    app.window(cx, |w, _| {
        let (why, button) = (w.find("pr-facts-0").bounds(), w.find("pr-again-0").bounds());
        assert!(why.size.width > gpui_kit::px(100.) && why.right() <= button.left());
    });
}

/// Beside a common title the box had room for "C…" of them, next to the button that merges.
#[gpui_kit::test]
fn on_the_result_page_what_stands_about_a_pr_has_its_own_line(cx: &mut TestAppContext) {
    let mut one = pr(7, "t_root", &state("OPEN"));
    one["title"] = json!("Let visitors book a lesson online and pay for it");
    let app = open(cx, json!({"items": [one], "failed": []}), 1280.);
    app.window(cx, |w, _| {
        let (facts, title) = (w.find("pr-facts-0").bounds(), w.find("pr-title-0").bounds());
        assert!(facts.top() >= title.bottom());
        assert!(w.find("result-made").bounds().contains(&facts.center()));
    });
}

//! Headless tests of the PR at the end of a subtask's row (Luke 12/31).
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::nav;
use captain_desktop::app::routes::{Route, TaskTab};
use captain_desktop::store::model::Data;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};
use support::{TestApp, node};

fn data() -> Data {
    let mut d = support::sample();
    d.nodes = vec![
        node("t_root", None, "重写登录流程", "running"),
        node("t_own", Some("t_root"), "加重试", "done"),
        node("t_in", Some("t_root"), "写测试", "done"),
        node("t_ran", Some("t_root"), "跑一遍测试", "done"),
        node("t_two", Some("t_root"), "改两处", "running"),
    ];
    d.loose_asks.clear();
    d
}

fn pr(task: &str, n: u32, state: &str) -> Value {
    json!({"taskId": task, "url": format!("https://github.com/o/r/pull/{n}"),
        "key": format!("o/r#{n}"), "title": "x", "doing": {"state": "none"},
        "status": {"state": state, "draft": false, "checks": "SUCCESS",
            "review": null, "mergeable": "MERGEABLE", "headSha": "a"}})
}

/// The app on the main task's page, with its PRs read.
fn open(cx: &mut TestAppContext) -> TestApp {
    let mut d = data();
    let app = support::open(cx, d.clone());
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(|method, _| {
                Ok(match method {
                    "task.allPrs" => json!({"trees": [{"rootId": "t_root", "failed": [], "items": [
                        pr("t_root", 214, "OPEN"), pr("t_own", 220, "OPEN"),
                        pr("t_two", 5, "OPEN"), pr("t_two", 6, "MERGED"),
                    ]}]}),
                    "code.diff" => json!({"files": [
                        {"path": "a.rs", "status": "modified", "tasks": ["t_in", "t_own"]},
                    ], "pending": []}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
    app.go(cx, page("t_root", TaskTab::Work));
    d.bumps.insert("source".into(), 1);
    support::wait(cx, 2100);
    app.set_data(cx, d);
    // The tree opens on the clock.
    for _ in 0..30 {
        app.window(cx, gpui_kit::Window::simulate_next_frame);
        support::wait(cx, 50);
    }
    app
}

fn page(id: &str, tab: TaskTab) -> Route {
    Route::Task { id: id.into(), tab }
}

fn on(cx: &mut TestAppContext) -> Route {
    cx.update(|cx| nav::navigator(cx).read(cx).current().clone())
}

#[gpui_kit::test]
fn each_subtask_says_which_pr_has_its_work(cx: &mut TestAppContext) {
    let app = open(cx);
    app.window(cx, |w, _| {
        let said = |id: &'static str| w.try_find(id).and_then(|e| e.label().map(str::to_owned));
        assert_eq!(said("task-pr-t_own").as_deref(), Some("#220 · 开着"));
        let part = "在「重写登录流程」的 PR #214 里，点开看它改了什么";
        assert_eq!(said("task-pr-t_in").as_deref(), Some(part));
        // It changed nothing.
        assert_eq!(said("task-pr-t_ran"), None);
        // The main task's own is on the line under its name.
        assert_eq!(said("task-pr-t_root"), None);
        // The PR's mark says that it is not merged; its agent at work is news of its own.
        assert_eq!(said("task-state-t_own"), None);
        assert_eq!(said("task-state-t_two").as_deref(), Some("进行中"));
    });
}

#[gpui_kit::test]
fn a_press_opens_github_the_change_or_the_list(cx: &mut TestAppContext) {
    let app = open(cx);
    app.window(cx, |w, cx| w.click("task-pr-t_own", cx));
    let url = "https://github.com/o/r/pull/220";
    assert_eq!(cx.opened_url().as_deref(), Some(url));
    // The row under it stayed out of it.
    assert_eq!(on(cx), page("t_root", TaskTab::Work));
    app.window(cx, |w, cx| w.click("task-pr-t_two", cx));
    app.window(cx, |w, _| assert!(w.try_find("sidebar-prs").is_some()));
    assert_eq!(on(cx), page("t_root", TaskTab::Work));
    app.window(cx, |w, cx| w.click("task-pr-t_in", cx));
    if on(cx) == page("t_root", TaskTab::Work) {
        // That press closed the list.
        app.window(cx, |w, cx| w.click("task-pr-t_in", cx));
    }
    assert_eq!(on(cx), page("t_in", TaskTab::Code));
}

#[gpui_kit::test]
fn git_is_not_asked_while_nothing_finishes(cx: &mut TestAppContext) {
    let app = open(cx);
    // The task's page asks for its files' names too.
    app.go(cx, Route::Home);
    let asked = |cx: &mut TestAppContext| {
        let calls = app.calls(cx).into_iter();
        calls.filter(|c| c.method == "code.diff").count()
    };
    let row = |cx: &mut TestAppContext| app.window(cx, |w, _| w.try_find("task-pr-t_in").is_some());
    assert!(row(cx));
    let before = asked(cx);
    let mut d = data();
    d.bumps.insert("run".into(), 50);
    app.set_data(cx, d.clone());
    support::wait(cx, 61_000);
    assert_eq!(asked(cx), before);
    d.nodes[4].display_state = "done".into();
    app.set_data(cx, d);
    support::wait(cx, 100);
    assert!(row(cx));
    // It has PRs of its own, but what it brought to the branch may be another's file too.
    assert_eq!(asked(cx), before + 1);
}

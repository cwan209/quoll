//! Headless test: the daemon hears of the cancelled task on screen, and of no other.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use captain_desktop::app::routes::Route;
use gpui_kit::TestAppContext;
use serde_json::json;

/// How often the daemon heard that `t_root` is on screen.
fn told(app: &support::TestApp, cx: &mut TestAppContext) -> usize {
    cx.run_until_parked();
    let calls = app.calls(cx);
    let told = calls.iter().filter(|c| c.method == "task.onScreen");
    told.inspect(|c| assert_eq!(c.params, json!({"id": "t_root"})))
        .count()
}

#[gpui_kit::test]
fn the_daemon_hears_of_a_cancelled_task_while_it_is_open(cx: &mut TestAppContext) {
    let mut data = support::sample();
    let app = support::open(cx, data.clone());
    app.go(cx, Route::task("t_a"));
    assert_eq!(told(&app, cx), 0, "it goes on");
    let root = data.nodes.iter_mut().find(|n| n.id == "t_root").unwrap();
    root.intent = "cancelled".into();
    app.set_data(cx, data);
    assert_eq!(told(&app, cx), 1, "its subtask is open");
    cx.executor().advance_clock(Duration::from_secs(31));
    assert_eq!(told(&app, cx), 2);
    app.go(cx, Route::Home);
    cx.executor().advance_clock(Duration::from_secs(120));
    assert_eq!(told(&app, cx), 2, "left");
}

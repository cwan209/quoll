//! Headless tests of the finished tasks at the bottom of the sidebar (Luke 12/29).
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::routes::{Route, TaskTab};
use captain_desktop::store::model::{Ask, Data};
use captain_desktop::views::sidebar::kept;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;
use support::{TestApp, node};

/// Two finished tasks stand before the sample's own.
fn data() -> Data {
    let mut d = support::sample();
    d.nodes.insert(0, node("t_old", None, "删旧开关", "done"));
    d.nodes
        .insert(1, node("t_older", None, "升级 Node", "done"));
    d
}

/// The rows there are, from the top.
fn rows(app: &TestApp, cx: &mut TestAppContext) -> Vec<&'static str> {
    // A tree opens and closes on the clock.
    for _ in 0..30 {
        app.window(cx, gpui_kit::Window::simulate_next_frame);
        support::wait(cx, 50);
    }
    let ids = ["task-t_old", "task-t_older", "task-t_root", "sidebar-done"];
    let mut at: Vec<(f32, &str)> = app.window(cx, |w, _| {
        ids.into_iter()
            .filter_map(|id| Some((f32::from(w.try_find(id)?.bounds().origin.y), id)))
            .collect()
    });
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.into_iter().map(|(_, id)| id).collect()
}

fn finish(app: &TestApp, cx: &mut TestAppContext, d: &mut Data, state: &str) {
    for n in &mut d.nodes {
        if n.id == "t_old" {
            n.display_state = state.into();
        }
    }
    app.set_data(cx, d.clone());
}

#[gpui_kit::test]
fn finished_tasks_are_folded_under_one_line_at_the_bottom(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
    app.window(cx, |w, cx| {
        assert_eq!(w.find("sidebar-done").label(), Some("已完成 · 2"));
        w.click("sidebar-done", cx);
    });
    let open = ["task-t_root", "sidebar-done", "task-t_old", "task-t_older"];
    assert_eq!(rows(&app, cx), open);
    // The button works there too.
    app.window(cx, |w, cx| w.hover("task-t_old", cx));
    // The second half of a double click lands on the task below (exploratory HS258, 12/29).
    app.window(cx, |w, cx| w.double_click("archive-t_old", cx));
    let calls = app.calls(cx);
    let archived = calls.iter().filter(|c| c.method == "task.archive");
    assert_eq!(archived.count(), 1);
    app.window(cx, |w, cx| w.click("sidebar-done", cx));
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
}

#[gpui_kit::test]
fn one_that_needs_the_person_or_more_work_stays_above(cx: &mut TestAppContext) {
    let mut d = data();
    d.loose_asks.push(Ask {
        id: "a_9".into(),
        task_id: Some("t_old".into()),
        state: "open".into(),
        kind: "stuck".into(),
        ..Ask::default()
    });
    let app = support::open(cx, d.clone());
    let above = ["task-t_old", "task-t_root", "sidebar-done"];
    assert_eq!(rows(&app, cx), above);
    d.loose_asks.retain(|a| a.id != "a_9");
    app.set_data(cx, d.clone());
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
    finish(&app, cx, &mut d, "running");
    assert_eq!(rows(&app, cx), above);
}

#[gpui_kit::test]
fn one_that_just_finished_goes_down_once_it_was_looked_at(cx: &mut TestAppContext) {
    let mut d = data();
    d.nodes[0].display_state = "running".into();
    let app = support::open(cx, d.clone());
    finish(&app, cx, &mut d, "done");
    let above = ["task-t_old", "task-t_root", "sidebar-done"];
    assert_eq!(rows(&app, cx), above);
    // Not from under the pointer while its page is open.
    app.window(cx, |w, cx| w.click("task-t_old", cx));
    assert_eq!(rows(&app, cx), above);
    app.go(cx, Route::Home);
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
}

/// The page has a row, or nothing in the list would say where the person is.
#[gpui_kit::test]
fn the_task_of_the_page_shows_though_the_line_is_folded(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    app.go(
        cx,
        Route::Task {
            id: "t_older".into(),
            tab: TaskTab::Work,
        },
    );
    let on = ["task-t_root", "sidebar-done", "task-t_older"];
    assert_eq!(rows(&app, cx), on);
    app.go(cx, Route::Home);
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
}

#[gpui_kit::test]
fn what_finished_while_the_app_was_closed_is_news(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = kept::path(dir.path());
    std::fs::write(&file, r#"{"open":true,"seen":["t_older"]}"#).unwrap();
    cx.update(|cx| cx.set_global(kept::File::at(file.clone())));
    let app = support::open(cx, data());
    let new = ["task-t_old", "task-t_root", "sidebar-done", "task-t_older"];
    assert_eq!(rows(&app, cx), new);
    app.window(cx, |w, cx| w.click("sidebar-done", cx));
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text, r#"{"open":false,"seen":["t_older"]}"#);
}

fn prs(app: &TestApp, cx: &mut TestAppContext, state: &'static str) {
    prs_with(app, cx, state, "PENDING");
}

fn prs_with(app: &TestApp, cx: &mut TestAppContext, state: &'static str, checks: &'static str) {
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                Ok(match method {
                    "task.allPrs" => json!({"trees": [{"rootId": "t_old", "failed": [], "items": [{
                        "taskId": "t_old", "url": "https://github.com/o/r/pull/7",
                        "key": "o/r#7", "title": "Flags", "doing": {"state": "none"},
                        "status": {"state": state, "draft": false, "checks": checks,
                            "review": null, "mergeable": "MERGEABLE", "headSha": "a"},
                    }]}]}),
                    _ => json!({"items": []}),
                })
            });
        });
    });
}

/// Folded away, its open PR was gone from sight too.
#[gpui_kit::test]
fn a_finished_task_stays_above_until_its_pr_is_in(cx: &mut TestAppContext) {
    let mut d = data();
    let app = support::open(cx, d.clone());
    prs(&app, cx, "OPEN");
    d.bumps.insert("source".into(), 1);
    support::wait(cx, 2100);
    app.set_data(cx, d.clone());
    assert_eq!(
        rows(&app, cx),
        ["task-t_old", "task-t_root", "sidebar-done"]
    );
    app.window(cx, |w, _| {
        assert_eq!(w.find("task-prs-t_old").label(), Some("#7 · CI 在跑"));
        assert!(w.try_find("task-prs-t_root").is_none());
    });
    prs(&app, cx, "MERGED");
    d.bumps.insert("source".into(), 2);
    // Not at once: agents make news all the time.
    app.set_data(cx, d);
    support::wait(cx, 2100);
    assert_eq!(rows(&app, cx), ["task-t_root", "sidebar-done"]);
}

/// Exploratory HS293, 12/30: the daemon has no news for checks that began.
#[gpui_kit::test]
fn an_open_pr_is_read_again_without_news(cx: &mut TestAppContext) {
    let mut d = data();
    let app = support::open(cx, d.clone());
    prs_with(&app, cx, "OPEN", "FAILURE");
    d.bumps.insert("source".into(), 1);
    support::wait(cx, 2100);
    app.set_data(cx, d);
    support::wait(cx, 100);
    let line = |cx: &mut TestAppContext| {
        app.window(cx, |w, _| {
            w.find("task-prs-t_old").label().map(str::to_owned)
        })
    };
    assert_ne!(line(cx).as_deref(), Some("#7 · CI 在跑"));
    prs(&app, cx, "OPEN");
    support::wait(cx, 31_000);
    assert_eq!(line(cx).as_deref(), Some("#7 · CI 在跑"));
    // Nothing is open any more: nobody asks.
    prs(&app, cx, "MERGED");
    support::wait(cx, 31_000);
    let asked = |cx: &mut TestAppContext| {
        let calls = app.calls(cx);
        calls.iter().filter(|c| c.method == "task.allPrs").count()
    };
    let before = asked(cx);
    support::wait(cx, 61_000);
    assert_eq!(asked(cx), before);
}

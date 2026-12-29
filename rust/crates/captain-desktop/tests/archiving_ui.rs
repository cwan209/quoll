//! Headless tests of a task being archived: it shows at the click, and goes back if it fails.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::app::routes::{Route, TaskTab};
use captain_desktop::store::live::Reply;
use captain_desktop::store::model::{Data, Run};
use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::json;
use support::{TestApp, node};

/// The sample, a finished task under it, and `t_b` waiting for `t_a` with an agent of its own.
fn data() -> Data {
    let mut d = support::sample();
    d.nodes.push(node("t_done", None, "旧任务", "done"));
    d.nodes[1].current_run_id = Some("r_a".into());
    let run = Run {
        id: "r_a".into(),
        task_id: Some("t_a".into()),
        role: "worker".into(),
        state: "working".into(),
        ..Run::default()
    };
    d.runs.insert(run.id.clone(), run);
    d.deps = vec![captain_desktop::store::model::Dep {
        blocker_id: "t_a".into(),
        blocked_id: "t_b".into(),
        ..Default::default()
    }];
    d
}

fn hold(app: &TestApp, cx: &mut TestAppContext, method: &str) -> async_channel::Sender<Reply> {
    cx.update(|cx| app.store.update(cx, |s, _| s.hold(method)))
}

fn send(cx: &mut TestAppContext, to: &async_channel::Sender<Reply>, reply: Reply) {
    to.try_send(reply).unwrap();
    cx.run_until_parked();
}

/// Archives through the menu on `at`, the dialog included.
fn archive(app: &TestApp, cx: &mut TestAppContext, at: &'static str) {
    app.window(cx, |w, cx| w.right_click(at, cx));
    app.window(cx, |w, cx| support::click_label(w, "归档…", cx));
    app.window(cx, |w, cx| w.click("ok", cx));
}

fn label(app: &TestApp, cx: &mut TestAppContext, id: &'static str) -> Option<String> {
    app.window(cx, |w, _| Some(w.try_find(id)?.label()?.to_owned()))
}

/// What the sidebar says of every task and where each row is.
fn rows(app: &TestApp, cx: &mut TestAppContext) -> Vec<(String, f32, f32)> {
    app.window(cx, |w, _| {
        ["task-t_root", "task-t_a", "task-t_b", "task-t_done"]
            .into_iter()
            .filter_map(|id| {
                let row = w.try_find(id)?;
                let b = row.bounds();
                let (y, high) = (f32::from(b.origin.y), f32::from(b.size.height));
                Some((row.label()?.to_owned(), y, high))
            })
            .collect()
    })
}

fn archiving(rows: &[(String, f32, f32)]) -> usize {
    rows.iter().filter(|r| r.0.ends_with("归档中")).count()
}

fn places(rows: &[(String, f32, f32)]) -> Vec<(f32, f32)> {
    rows.iter().map(|r| (r.1, r.2)).collect()
}

fn sent(app: &TestApp, cx: &mut TestAppContext) -> usize {
    let calls = app.calls(cx);
    calls.iter().filter(|c| c.method == "task.archive").count()
}

#[gpui_kit::test]
fn the_sidebar_shows_it_before_the_first_answer(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    let before = rows(&app, cx);
    let prs = hold(&app, cx, "task.prs");
    let answer = hold(&app, cx, "task.archive");
    archive(&app, cx, "task-t_root");
    assert_eq!(sent(&app, cx), 0, "it still asks for the PRs");
    let now = rows(&app, cx);
    assert_eq!(archiving(&now), 3, "{now:?}");
    assert_eq!(places(&now), places(&before));
    assert_eq!(label(&app, cx, "sidebar-notice"), None);
    send(cx, &prs, Ok(json!({})));
    assert_eq!(sent(&app, cx), 1);
    // Its agents stop on the way: that is not news about the task.
    let mut stopped = data();
    stopped.nodes[1].display_state = "todo".into();
    stopped.runs.get_mut("r_a").unwrap().ended_at = Some("2026-12-25T00:00:00Z".into());
    app.set_data(cx, stopped);
    assert_eq!(rows(&app, cx), now);
    // It still opens.
    app.window(cx, |w, cx| w.click("task-t_b", cx));
    assert!(matches!(app.route(cx), Route::Task { id, .. } if id == "t_b"));
    send(cx, &answer, Ok(json!({})));
    let said = label(&app, cx, "sidebar-notice");
    assert!(said.unwrap().starts_with("已归档「重写登录流程」"));
}

#[gpui_kit::test]
fn a_finished_task_says_it_without_moving_the_rows(cx: &mut TestAppContext) {
    let mut d = data();
    d.nodes.push(node("t_last", None, "最后", "done"));
    let app = support::open(cx, d);
    support::open_done(&app, cx);
    let last = |cx: &mut TestAppContext| app.window(cx, |w, _| w.find("task-t_last").bounds());
    let before = last(cx);
    let _answer = hold(&app, cx, "task.archive");
    archive(&app, cx, "task-t_done");
    let word = label(&app, cx, "task-state-t_done");
    assert_eq!(word.as_deref(), Some("归档中"));
    assert_eq!(last(cx), before);
}

#[gpui_kit::test]
fn the_page_title_and_the_tree_show_it_at_once(cx: &mut TestAppContext) {
    for (tab, at, shown, notice) in [
        (
            TaskTab::Work,
            "detail-title",
            &["detail-title"][..],
            "task-notice",
        ),
        (
            TaskTab::Plan,
            "node-t_root",
            &["node-t_root", "node-t_a", "node-t_b"],
            "plan-notice",
        ),
    ] {
        let app = support::open(cx, data());
        let id = "t_root".into();
        app.go(cx, Route::Task { id, tab });
        app.window(cx, |_, _| {});
        let before: Vec<_> = shown.iter().map(|id| label(&app, cx, id)).collect();
        let answer = hold(&app, cx, "task.archive");
        archive(&app, cx, at);
        for id in shown {
            let says = label(&app, cx, id).unwrap();
            assert!(says.ends_with("归档中"), "{id}: {says}");
        }
        assert_eq!(archiving(&rows(&app, cx)), 3);
        let no = CaptainError::new(ErrorCode::Conflict, "busy");
        send(cx, &answer, Err(no));
        let after: Vec<_> = shown.iter().map(|id| label(&app, cx, id)).collect();
        assert_eq!(after, before);
        let why = label(&app, cx, notice).unwrap();
        assert!(why.starts_with("归档不了："), "{why}");
    }
}

#[gpui_kit::test]
fn a_failure_or_a_lost_connection_puts_it_back_and_says_why(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    let before = rows(&app, cx);
    for lost in [false, true] {
        let answer = hold(&app, cx, "task.archive");
        archive(&app, cx, "task-t_root");
        assert_eq!(archiving(&rows(&app, cx)), 3);
        assert_eq!(label(&app, cx, "sidebar-notice"), None, "the last failure");
        if lost {
            drop(answer);
            cx.run_until_parked();
        } else {
            send(
                cx,
                &answer,
                Err(CaptainError::new(ErrorCode::Conflict, "busy")),
            );
        }
        assert_eq!(rows(&app, cx), before);
        let why = label(&app, cx, "sidebar-notice").unwrap();
        assert!(why.starts_with("归档不了："), "{why}");
        assert_eq!(why.contains("没连上"), lost, "{why}");
    }
}

#[gpui_kit::test]
fn an_old_list_does_not_bring_it_back(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    support::open_done(&app, cx);
    archive(&app, cx, "task-t_root");
    assert_eq!(sent(&app, cx), 1);
    // The answer is there, and a list read before it comes after it.
    let mut old = data();
    old.nodes[2].title = "写更多测试".into();
    app.set_data(cx, old);
    assert_eq!(archiving(&rows(&app, cx)), 3);
    let mut new = data();
    new.nodes.retain(|n| n.id == "t_done");
    app.set_data(cx, new);
    assert_eq!(rows(&app, cx).len(), 1);
    // Restored later, it is a task like any other.
    app.set_data(cx, data());
    let back = rows(&app, cx);
    assert_eq!((back.len(), archiving(&back)), (4, 0));
}

#[gpui_kit::test]
fn a_task_restored_before_the_list_was_read_is_no_longer_archiving(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    archive(&app, cx, "task-t_root");
    let mut other = data();
    other.restored.insert("t_done".into(), 1);
    app.set_data(cx, other);
    assert_eq!(archiving(&rows(&app, cx)), 3, "another one was");
    let mut back = data();
    back.restored.insert("t_root".into(), 1);
    app.set_data(cx, back);
    assert_eq!(archiving(&rows(&app, cx)), 0);
}

#[gpui_kit::test]
fn work_that_cannot_be_kept_asks_and_then_archives_again(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    let before = rows(&app, cx);
    let answer = hold(&app, cx, "task.archive");
    archive(&app, cx, "task-t_root");
    let refused = CaptainError::new(ErrorCode::Forbidden, "uncommitted changes").with_data(
        json!({"dirtyWorktrees": [{"taskId": "t_b", "path": "/w/t_b", "files": ["vendored/"]}]}),
    );
    send(cx, &answer, Err(refused));
    assert!(label(&app, cx, "leftovers-t_b").is_some());
    assert_eq!(rows(&app, cx), before);
    app.window(cx, |w, cx| w.click("leftovers-discard", cx));
    assert_eq!(archiving(&rows(&app, cx)), 3);
    let last = app.calls(cx).pop().unwrap();
    assert_eq!(
        (last.method.as_str(), &last.params["force"]),
        ("task.archive", &json!(true))
    );
}

fn asked(app: &TestApp, cx: &mut TestAppContext) -> bool {
    app.window(cx, |w, _| w.try_find("ok").is_some())
}

/// Luke 12/29: a button on the row, under the pointer. What is finished goes at the click.
#[gpui_kit::test]
fn the_button_under_the_pointer_archives_a_finished_task(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    support::open_done(&app, cx);
    let _answer = hold(&app, cx, "task.archive");
    let _prs = hold(&app, cx, "task.prs");
    let before = rows(&app, cx);
    app.window(cx, |w, cx| w.hover("task-t_done", cx));
    assert_eq!(rows(&app, cx), before);
    let page = app.route(cx);
    app.window(cx, |w, cx| w.click("archive-t_done", cx));
    assert!(!asked(&app, cx));
    let done = label(&app, cx, "task-t_done");
    assert_eq!(done.as_deref(), Some("旧任务 · 归档中"));
    // It only archives: the page stays, and there is nothing left to press.
    app.window(cx, |w, _| assert!(w.try_find("archive-t_done").is_none()));
    assert_eq!(app.route(cx), page);
}

/// The sample's tree has an agent at work.
#[gpui_kit::test]
fn the_button_asks_before_it_stops_an_agent(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    app.window(cx, |w, cx| w.hover("task-t_root", cx));
    app.window(cx, |w, cx| w.click("archive-t_root", cx));
    assert!(asked(&app, cx));
    assert_eq!(sent(&app, cx), 0);
    app.window(cx, |w, cx| w.click("ok", cx));
    assert_eq!(sent(&app, cx), 1);
}

/// Beside a name of any length, with the button and without it.
#[gpui_kit::test]
fn the_button_moves_and_covers_no_name(cx: &mut TestAppContext) {
    let app = support::open(cx, data());
    support::open_done(&app, cx);
    for state in ["done", "todo"] {
        for letters in 4..40 {
            let mut d = data();
            d.nodes.retain(|n| n.id != "t_done");
            d.nodes
                .push(node("t_done", None, &"m".repeat(letters), state));
            app.set_data(cx, d);
            app.window(cx, |w, cx| w.hover("sidebar-home", cx));
            let name = app.window(cx, |w, _| w.find("title-t_done").bounds());
            app.window(cx, |w, cx| w.hover("task-t_done", cx));
            app.window(cx, |w, _| {
                assert_eq!(w.find("title-t_done").bounds(), name);
                let button = w.find("archive-t_done").bounds();
                // Below the name it may reach into the air under the letters.
                let beside = button.origin.x >= name.right();
                let below = button.origin.y >= name.bottom() - gpui_kit::px(3.);
                assert!(beside || below, "{letters} {state}");
            });
        }
    }
}

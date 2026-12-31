//! Headless tests of the list of pages a task is based on (Luke 12/31).
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_desktop::views::task::related_view::RelatedLinks;
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, AppContext as _, Context, TestAppContext, Window, WindowHandle, px, size};
use serde_json::json;

const TICKET: &str = "https://acme.atlassian.net/browse/ABC-123";

/// The list alone in a window, on a daemon whose main task has `brief`.
fn open(cx: &mut TestAppContext, brief: &'static str) -> (support::TestApp, WindowHandle<Root>) {
    let app = support::open(cx, support::sample());
    cx.update(|cx| {
        app.store.update(cx, |s, _| {
            s.answer_with(move |method, _| {
                let root = json!({"id": "t_root", "title": "登录", "version": 7, "brief": brief});
                Ok(match method {
                    "task.get" => json!({"task": root}),
                    "task.tree" => json!({"nodes": [root, {
                        "id": "t_b", "title": "写测试", "parentId": "t_root", "version": 1,
                        "brief": "照 https://github.com/acme/shop/blob/main/docs/auth-design.md 做"
                    }]}),
                    _ => json!({}),
                })
            });
        });
    });
    let store = app.store.clone();
    let list = cx.open_window(
        size(px(330.), px(500.)),
        |window, cx: &mut Context<Root>| {
            let view = cx.new(|cx| RelatedLinks::new(store, "t_root".into(), cx));
            Root::new(view, window, cx)
        },
    );
    cx.run_until_parked();
    (app, list)
}

fn with<R>(
    list: WindowHandle<Root>,
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    let out = cx.update_window(list.into(), |_, w, cx| {
        w.render_frame(cx);
        f(w, cx)
    });
    cx.run_until_parked();
    out.unwrap()
}

#[gpui_kit::test]
fn every_page_of_the_tree_is_a_row_that_opens_it(cx: &mut TestAppContext) {
    let brief = "[ABC-123 登录一天就掉线](https://acme.atlassian.net/browse/ABC-123)";
    let (app, list) = open(cx, brief);
    with(list, cx, |w, _| {
        let label = |id: &'static str| w.find(id).label().map(str::to_owned);
        assert_eq!(
            label("related-0").as_deref(),
            Some("ABC-123 登录一天就掉线, Jira")
        );
        assert_eq!(
            label("related-1").as_deref(),
            Some("auth-design.md, GitHub · acme/shop · 写测试")
        );
        assert!(w.try_find("related-2").is_none());
    });
    with(list, cx, |w, cx| w.click("related-0", cx));
    assert_eq!(cx.opened_url().as_deref(), Some(TICKET));

    // Read again when a text may have changed, not on other news.
    let reads = |cx: &mut TestAppContext| {
        let calls = app.calls(cx);
        calls.iter().filter(|c| c.method == "task.tree").count()
    };
    let before = reads(cx);
    let mut data = support::sample();
    data.bumps.insert("run".into(), 1);
    app.set_data(cx, data.clone());
    assert_eq!(reads(cx), before);
    data.nodes[2].version += 1;
    app.set_data(cx, data);
    assert_eq!(reads(cx), before + 1);
}

#[gpui_kit::test]
fn the_plus_adds_a_page_to_the_task(cx: &mut TestAppContext) {
    let (app, list) = open(cx, "七天。");
    let types = |cx: &mut TestAppContext, text: &str| {
        with(list, cx, |w, cx| w.input(text, cx));
        with(list, cx, |w, cx| w.press("enter", cx));
    };
    with(list, cx, |w, cx| w.click("related-add", cx));
    types(cx, "ABC-123");
    with(list, cx, |w, _| {
        assert!(
            w.find("related-refused")
                .label()
                .unwrap()
                .contains("网页地址")
        );
    });
    // Closed and opened again, the box is empty.
    with(list, cx, |w, cx| w.click("related-add", cx));
    with(list, cx, |w, cx| w.click("related-add", cx));
    types(cx, TICKET);
    let calls = app.calls(cx);
    let sent = calls
        .iter()
        .find(|c| c.method == "task.update")
        .expect("sent");
    assert_eq!(
        sent.params,
        json!({"id": "t_root", "expectVersion": 7, "patch": {"brief": format!("七天。\n\n{TICKET}")}})
    );
}

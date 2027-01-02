//! Headless test of the page for someone who opens Quoll for the first time.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use captain_desktop::app::frame::Frame;
use captain_desktop::store::model::Captain;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};

fn setup(claude: &str, folders: &Value) -> Value {
    json!({
        "needed": true, "workspace": null, "fixed": false, "restart": false, "folders": folders,
        "programs": [{"program": "claude", "state": claude}, {"program": "codex", "state": "missing"}],
        "chat": ["claude", "codex"], "github": "signed_out",
    })
}

#[gpui_kit::test]
fn a_sign_in_opens_the_way_and_start_keeps_the_folder(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    let now = Rc::new(RefCell::new(setup(
        "signed_out",
        &json!([{"path": "/srv/repos", "repos": 12}]),
    )));
    let says = Rc::clone(&now);
    app.store.update(cx, |s, _| {
        s.answer_with(move |method, _| {
            let mut said = says.borrow().clone();
            said["needed"] = json!(method != "setup.choose");
            Ok(said)
        });
    });
    app.frame.update(cx, Frame::first_open);
    cx.run_until_parked();
    app.window(cx, |w, cx| {
        assert_eq!(
            w.find("first-title").label(),
            Some("登录 Claude 或 Codex，一个就行")
        );
        assert!(w.try_find("sidebar").is_none(), "one thing at a time");
        let folder = w.find("first-folder");
        assert!(
            folder
                .label()
                .unwrap()
                .contains("/srv/repos，里面有 12 个仓库")
        );
        w.click("first-start", cx);
        w.click("first-agent-0-do", cx);
    });
    app.window(cx, |w, _| assert!(w.try_find("first-terminal").is_some()));
    let called = |cx: &mut TestAppContext, m: &str| app.calls(cx).iter().any(|c| c.method == m);
    assert!(!called(cx, "setup.choose"), "nothing starts signed out");

    now.borrow_mut()["programs"][0]["state"] = json!("signed_in");
    support::wait(cx, 3_100);
    app.window(cx, |w, cx| {
        assert_eq!(w.find("first-title").label(), Some("可以开始了"));
        assert!(w.try_find("first-terminal").is_none(), "it is through");
        assert!(
            w.try_find("first-agent-0").is_none() && w.try_find("first-agent-1").is_none(),
            "what is fine is not listed"
        );
        w.click("first-start", cx);
    });
    cx.run_until_parked();
    let calls = app.calls(cx);
    let chose = calls.iter().find(|c| c.method == "setup.choose").unwrap();
    assert_eq!(chose.params, json!({"workspace": "/srv/repos"}));
    app.window(cx, |w, _| {
        assert!(w.try_find("first-open").is_none());
        assert!(w.try_find("sidebar").is_some());
    });
}

#[gpui_kit::test]
fn without_a_folder_nothing_starts(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    app.store.update(cx, |s, _| {
        s.answer_with(|_, _| Ok(setup("signed_in", &json!([]))));
    });
    app.frame.update(cx, Frame::first_open);
    cx.run_until_parked();
    app.window(cx, |w, cx| {
        assert_eq!(w.find("first-title").label(), Some("先选放仓库的文件夹"));
        w.click("first-start", cx);
    });
    assert!(!app.calls(cx).iter().any(|c| c.method == "setup.choose"));
}

/// Nobody talked to Quoll yet: one click sends a whole first message.
#[gpui_kit::test]
fn a_first_message_is_picked_and_sent(cx: &mut TestAppContext) {
    let mut data = support::sample();
    data.connected = false;
    let app = support::open(cx, data.clone());
    app.store.update(cx, |s, _| {
        s.answer_with(|_, _| {
            Ok(json!({"workspace": "/srv", "workspaceIsRepo": false, "repos": ["shop"]}))
        });
    });
    data.connected = true;
    data.captain = Some(Captain {
        mode: "off".into(),
        ..Captain::default()
    });
    app.set_data(cx, data);
    cx.run_until_parked();
    app.window(cx, |w, cx| w.click("first-words-explain", cx));
    cx.run_until_parked();
    let calls = app.calls(cx);
    let sent = calls.iter().find(|c| c.method == "captain.send").unwrap();
    assert!(sent.params.to_string().contains("讲讲 shop 这个仓库"));
}

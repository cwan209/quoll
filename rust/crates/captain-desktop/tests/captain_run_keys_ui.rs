//! Headless tests of where typing goes around a command run from a ▶: to the command while it
//! runs (it may ask for a password), to the chat box again once it is over.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod support;

use captain_client::TermEvent;
use captain_desktop::app::{nav, shell};
use captain_desktop::store::Store;
use captain_desktop::views::captain::view::CaptainPanel;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, Context, Entity, TestAppContext, Window, WindowHandle, base::Root, px, size};

struct Panel {
    store: Entity<Store>,
    win: WindowHandle<Root>,
}

fn ends(cx: &mut TestAppContext, code: i64) {
    let pane = cx.update(|cx| CaptainPanel::run_pane("t", "sudo ls", cx).unwrap());
    pane.update(cx, |p, cx| {
        p.feed(
            TermEvent::Ended {
                state: "exited".into(),
                exit_code: Some(code),
            },
            cx,
        );
    });
    cx.run_until_parked();
}

fn prints(cx: &mut TestAppContext, output: &str) {
    let pane = cx.update(|cx| CaptainPanel::run_pane("t", "sudo ls", cx).unwrap());
    let output = TermEvent::Output(output.as_bytes().to_vec());
    pane.update(cx, |p, cx| p.feed(output, cx));
    cx.run_until_parked();
}

impl Panel {
    /// The Captain panel, with half a message in its box and the ▶ of an answer's block clicked.
    fn running(cx: &mut TestAppContext) -> Self {
        cx.update(gpui_kit::init);
        let store = cx.update(|cx| {
            let s = nav::install(|_| Store::fake(support::sample()), cx).store;
            shell::install(cx);
            s.update(cx, |s, _| {
                s.answer_with(|m, _| {
                    Ok(if m == "captain.history" {
                        serde_json::json!({"nextCursor": null, "items": [{"id": "m_1",
                            "runId": "r_1", "turnId": "t", "origin": "user",
                            "kind": "assistant_text", "body": "```bash\nsudo ls\n```", "ok": null,
                            "createdAt": "2026-12-20T00:00:00Z"}]})
                    } else {
                        serde_json::json!({})
                    })
                });
            });
            s
        });
        let win = cx.open_window(
            size(px(900.), px(700.)),
            |window, cx: &mut Context<Root>| {
                let view = cx.new(|cx| CaptainPanel::new(window, cx));
                Root::new(view, window, cx)
            },
        );
        cx.update(|cx| {
            store.update(cx, |s, cx| {
                let mut d = s.data().clone();
                d.bumps.insert("captain".into(), 1);
                s.set_data(d, cx);
            });
        });
        cx.run_until_parked();
        let p = Self { store, win };
        p.step(cx, |w, cx| w.click("captain-input", cx));
        p.step(cx, |w, cx| w.input("草稿", cx));
        p.step(cx, |w, cx| {
            w.hover("run-block-0", cx);
            w.click("run-block-0-run", cx);
        });
        p
    }

    /// Runs `f` after a fresh frame, then lets effects settle.
    fn step<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let out = cx
            .update_window(self.win.into(), |_, w, cx| {
                w.render_frame(cx);
                f(w, cx)
            })
            .unwrap();
        cx.run_until_parked();
        out
    }

    /// Types `text` and Enter without a click.
    fn enter(&self, cx: &mut TestAppContext, text: &str) {
        self.step(cx, |w, cx| w.input(text, cx));
        self.step(cx, |w, cx| w.press("enter", cx));
    }

    /// What went to Captain from the input box.
    fn sent(&self, cx: &mut TestAppContext) -> Vec<String> {
        let calls = cx.update(|cx| self.store.read(cx).fake_calls());
        let texts = calls.iter().filter_map(|c| c.params["text"].as_str());
        texts.map(str::to_owned).collect()
    }

    /// What Quoll was told of the command.
    fn told(&self, cx: &mut TestAppContext) -> Vec<serde_json::Value> {
        let calls = cx.update(|cx| self.store.read(cx).fake_calls());
        let told = calls.into_iter().filter(|c| c.method == "captain.ran");
        told.map(|c| c.params).collect()
    }
}

/// Mac mini 12/22 (C21): a password typed for the command went to Captain.
#[gpui_kit::test]
fn typing_goes_to_the_command_until_the_person_leaves_it(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    p.enter(cx, "hunter2");
    assert!(p.sent(cx).is_empty(), "{:?}", p.sent(cx));
    // A wrong password ends it with the person typing it again: that does not go to Captain either.
    ends(cx, 1);
    p.enter(cx, "hunter2");
    assert!(p.sent(cx).is_empty(), "{:?}", p.sent(cx));
    p.step(cx, |w, cx| w.click("captain-input", cx));
    p.enter(cx, "续");
    assert_eq!(p.sent(cx), ["草稿续"]);
}

/// 12/28: after "y" and Enter the pane was gone and the next message was typed into nothing.
#[gpui_kit::test]
fn an_answered_command_gives_the_keys_back(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    p.enter(cx, "y");
    ends(cx, 0);
    p.enter(cx, "续");
    assert_eq!(p.sent(cx), ["草稿续"]);
}

#[gpui_kit::test]
fn a_line_half_typed_when_it_ends_stays_out_of_the_chat(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    p.step(cx, |w, cx| w.input("hun", cx));
    ends(cx, 0);
    p.enter(cx, "ter2");
    assert!(p.sent(cx).is_empty(), "{:?}", p.sent(cx));
}

#[gpui_kit::test]
fn a_command_that_asked_nothing_gives_the_keys_back(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    ends(cx, 0);
    p.enter(cx, "续");
    assert_eq!(p.sent(cx), ["草稿续"]);
}

/// Luke 12/28: "Run the command inside the conversation and pipe the output to quoll?"
#[gpui_kit::test]
fn quoll_hears_how_it_ended_and_what_it_printed(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    let lines: Vec<String> = (1..=30)
        .map(|n| format!("\u{1b}[32mline {n}\u{1b}[0m"))
        .collect();
    prints(cx, &lines.join("\r\n"));
    assert!(p.told(cx).is_empty());
    let while_running = p.step(cx, |w, _| w.find("run-block-0-out").bounds().size.height);
    ends(cx, 0);
    let told = p.told(cx);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["command"], "sudo ls");
    assert_eq!(told[0]["exitCode"], 0);
    let output = told[0]["output"].as_str().unwrap();
    assert!(
        output.starts_with("line 1\nline 2\n") && output.ends_with("line 30"),
        "{output}"
    );
    // Folded to its last lines, and Quoll is at work on it.
    let folded = p.step(cx, |w, _| {
        assert!(w.try_find("captain-thinking").is_some());
        let out = w.find("run-block-0-out");
        assert_eq!(out.label(), Some("✓ 已完成"));
        out.bounds().size.height
    });
    assert!(folded < while_running, "{folded:?} < {while_running:?}");
    p.step(cx, |w, cx| w.click("run-block-0-all", cx));
    let open = p.step(cx, |w, _| w.find("run-block-0-out").bounds().size.height);
    assert!(open > folded, "{open:?} > {folded:?}");
}

#[gpui_kit::test]
fn a_stopped_command_says_so_to_quoll(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    prints(cx, "half way");
    p.step(cx, |w, cx| w.click("run-block-0-stop", cx));
    let told = p.told(cx);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["output"], "half way");
    assert!(told[0].get("exitCode").is_none());
    p.enter(cx, "续");
    assert_eq!(p.sent(cx), ["草稿续"]);
}

/// The message around the pane took the click, and ⌃C for its own copy.
#[gpui_kit::test]
fn a_click_in_the_pane_gives_it_the_keys(cx: &mut TestAppContext) {
    let p = Panel::running(cx);
    p.step(cx, |w, cx| w.click("captain-input", cx));
    p.step(cx, |w, cx| w.click("term-pane", cx));
    p.step(cx, |w, cx| {
        let pane = CaptainPanel::run_pane("t", "sudo ls", cx).unwrap();
        assert!(pane.read(cx).focus_handle().is_focused(w), "the click");
        w.press("ctrl-c", cx);
    });
    let typed = cx.update(|cx| {
        let pane = CaptainPanel::run_pane("t", "sudo ls", cx).unwrap();
        pane.read(cx).shared.borrow().typed
    });
    assert!(typed);
}

#[gpui_kit::test]
fn the_output_is_there_after_a_restart(cx: &mut TestAppContext) {
    use captain_protocol::ran::Ran;
    let app = support::open(cx, support::sample());
    let row = |id: &str, origin: &str, kind: &str, body: &str| {
        serde_json::json!({"id": id, "runId": "r_1", "turnId": id, "origin": origin, "kind": kind,
            "body": body, "ok": null, "createdAt": "2026-12-20T00:00:00Z"})
    };
    let told = Ran {
        command: "git push".into(),
        exit_code: Some(1),
        output: "rejected".into(),
    };
    let page = serde_json::json!({"nextCursor": null, "items": [
        row("t1", "user", "assistant_text", "```bash\ngit push\n```"),
        row("t2", "system", "user_text", &told.message()),
    ]});
    cx.update(|cx| {
        app.store.update(cx, |s, cx| {
            s.answer_with(move |m, _| {
                Ok(if m == "captain.history" {
                    page.clone()
                } else {
                    serde_json::json!({})
                })
            });
            let mut d = s.data().clone();
            d.bumps.insert("captain".into(), 1);
            s.set_data(d, cx);
        });
    });
    cx.run_until_parked();
    app.window(cx, |w, _| {
        let out = w.find("run-block-0-out");
        assert_eq!(out.label(), Some("✗ 失败 · 退出码 1"));
        assert_eq!(w.find("run-block-0-text").label(), Some("rejected"));
        // What Quoll was told is not a message of its own.
        assert!(w.try_find("captain-msg-1").is_none());
    });
}

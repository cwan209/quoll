//! Speaking into Captain's input box, with a tape for a microphone and a fixed text for the model.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use captain_desktop::views::captain::dictate::Ears;
use captain_voice::model::Source;
use captain_voice::worker::{Failure, Recogniser, Recording, Voice};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Capslock, InputEvent as _, Modifiers, ModifiersChangedEvent, SharedString, TestAppContext,
};

struct Tape;

impl Recording for Tape {
    fn started(&self) -> bool {
        true
    }
    fn since(&self, from: usize) -> Vec<f32> {
        vec![0.1; 16_000 - from.min(16_000)]
    }
    fn finish(self: Box<Self>) -> Vec<f32> {
        vec![0.1; 16_000]
    }
}

struct Writes(&'static str);

impl Recogniser for Writes {
    fn text(&mut self, _: &[f32], _: &[String]) -> Result<String, Failure> {
        Ok(self.0.into())
    }
}

/// One byte stands for the model's file; it is there or not.
const MODEL: Source = Source {
    url: "http://127.0.0.1:1/model",
    file: "model",
    bytes: 1,
    sha256: "",
};

fn open(cx: &mut TestAppContext, dir: &Path, text: &'static str) -> support::TestApp {
    cx.executor().allow_parking();
    let dir = dir.to_owned();
    cx.update(|cx| {
        cx.set_global(Ears {
            model: MODEL,
            dir,
            open: Rc::new(move |_| {
                Voice::new(
                    Box::new(|| Ok(Box::new(Tape))),
                    Box::new(move || Ok(Box::new(Writes(text)))),
                )
            }),
        });
    });
    let app = support::open(cx, support::sample());
    app.window(cx, |w, cx| w.click("captain-input", cx));
    app
}

fn with_model() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("model"), "x").unwrap();
    dir
}

fn hold(app: &support::TestApp, cx: &mut TestAppContext, modifiers: Modifiers) {
    app.window(cx, |w, cx| {
        let ev = ModifiersChangedEvent {
            modifiers,
            capslock: Capslock { on: false },
        };
        w.dispatch_event(ev.to_platform_input(), cx);
    });
}

fn line(app: &support::TestApp, cx: &mut TestAppContext) -> String {
    app.window(cx, |w, _| {
        w.try_find("captain-voice")
            .and_then(|e| e.label().map(ToOwned::to_owned))
            .unwrap_or_default()
    })
}

/// Waits for the voice's own thread.
fn until(app: &support::TestApp, cx: &mut TestAppContext, what: &str) {
    for _ in 0..500 {
        cx.run_until_parked();
        let says = line(app, cx);
        if says.contains(what) && says.is_empty() == what.is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never said {what:?}, but {:?}", line(app, cx));
}

/// What stands in the box.
fn boxed(app: &support::TestApp, cx: &mut TestAppContext) -> String {
    app.window(cx, |w, _| {
        let all = w.within("captain-input").elements();
        let values = all.iter().filter_map(|e| e.value().map(ToOwned::to_owned));
        values.collect()
    })
}

/// Waits until the box says so.
fn reads(app: &support::TestApp, cx: &mut TestAppContext, what: &str) {
    for _ in 0..500 {
        cx.run_until_parked();
        if boxed(app, cx) == what {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the box never read {what:?}, but {:?}", boxed(app, cx));
}

fn sent(app: &support::TestApp, cx: &mut TestAppContext) -> Vec<SharedString> {
    app.window(cx, |w, cx| w.press("enter", cx));
    app.calls(cx)
        .iter()
        .filter(|c| c.method == "captain.send")
        .map(|c| c.params["text"].as_str().unwrap().to_owned().into())
        .collect()
}

#[gpui_kit::test]
fn holding_option_writes_at_the_cursor_and_sends_nothing(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "先别合并");
    app.window(cx, |w, cx| w.input("注意：", cx));
    hold(&app, cx, Modifiers::alt());
    assert_eq!(line(&app, cx), "", "held for a moment only");
    support::wait(cx, 300);
    until(&app, cx, "正在听");
    hold(&app, cx, Modifiers::none());
    until(&app, cx, "");
    assert!(app.calls(cx).iter().all(|c| c.method != "captain.send"));
    assert_eq!(sent(&app, cx), ["注意：先别合并"]);
}

#[gpui_kit::test]
fn option_with_another_key_is_that_shortcut(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "不该出现");
    app.window(cx, |w, cx| w.input("好", cx));
    // Fast: nothing begins.
    hold(&app, cx, Modifiers::alt());
    app.window(cx, |w, cx| w.press("alt-left", cx));
    support::wait(cx, 300);
    assert_eq!(line(&app, cx), "");
    hold(&app, cx, Modifiers::none());
    // Slow: what began is dropped.
    hold(&app, cx, Modifiers::alt());
    support::wait(cx, 300);
    until(&app, cx, "正在听");
    app.window(cx, |w, cx| w.press("alt-left", cx));
    assert_eq!(line(&app, cx), "");
    hold(&app, cx, Modifiers::none());
    assert_eq!(sent(&app, cx), ["好"]);
}

#[gpui_kit::test]
fn the_button_begins_and_ends_and_escape_drops(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "合并 PR 29715");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    until(&app, cx, "Esc 不要了");
    app.window(cx, |w, cx| w.press("escape", cx));
    assert_eq!(line(&app, cx), "");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    until(&app, cx, "正在听");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    until(&app, cx, "");
    // The keyboard is back in the box.
    assert_eq!(sent(&app, cx), ["合并 PR 29715"]);
}

#[gpui_kit::test]
fn silence_says_so(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    until(&app, cx, "正在听");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    until(&app, cx, "没听到说话");
    app.window(cx, |w, cx| w.click("captain-voice-close", cx));
    assert_eq!(line(&app, cx), "");
}

#[gpui_kit::test]
fn the_model_is_downloaded_only_after_a_yes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = open(cx, dir.path(), "x");
    // ⌥ is pressed for other things too, so it does not ask.
    hold(&app, cx, Modifiers::alt());
    support::wait(cx, 300);
    hold(&app, cx, Modifiers::none());
    assert_eq!(line(&app, cx), "");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    assert!(line(&app, cx).contains("不会传出去"));
    app.window(cx, |w, cx| w.click("captain-voice-no", cx));
    assert_eq!(line(&app, cx), "");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    app.window(cx, |w, cx| w.click("captain-voice-get", cx));
    // Nobody answers there: the way round is told.
    until(&app, cx, "没下载成");
    assert!(line(&app, cx).contains(MODEL.url));
}

#[gpui_kit::test]
fn a_build_that_cannot_hear_has_no_microphone(cx: &mut TestAppContext) {
    let app = support::open(cx, support::sample());
    app.window(cx, |w, _| assert!(w.try_find("captain-mic").is_none()));
}

#[gpui_kit::test]
fn the_words_appear_while_they_are_said_and_the_whole_replaces_them(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "先别合并。");
    app.window(cx, |w, cx| w.input("注意：", cx));
    hold(&app, cx, Modifiers::alt());
    support::wait(cx, 300);
    reads(&app, cx, "注意：先别合并");
    assert!(line(&app, cx).contains("正在听"));
    hold(&app, cx, Modifiers::none());
    reads(&app, cx, "注意：先别合并。");
    // One step back, however many times the words changed.
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    app.window(cx, |w, cx| w.press(undo, cx));
    reads(&app, cx, "注意：");
}

#[gpui_kit::test]
fn dropped_words_leave_the_box_as_it_was(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "fix it");
    app.window(cx, |w, cx| w.input("keep this", cx));
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    app.window(cx, |w, cx| w.press(all, cx));
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    reads(&app, cx, "fix it");
    app.window(cx, |w, cx| w.press("escape", cx));
    reads(&app, cx, "keep this");
}

#[gpui_kit::test]
fn enter_while_speaking_ends_it_and_sends_nothing(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "先别合并。");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    reads(&app, cx, "先别合并");
    assert!(sent(&app, cx).is_empty());
    reads(&app, cx, "先别合并。");
    until(&app, cx, "");
    assert_eq!(sent(&app, cx), ["先别合并。"]);
}

#[gpui_kit::test]
fn a_click_into_the_box_does_not_double_the_words(cx: &mut TestAppContext) {
    let dir = with_model();
    let app = open(cx, dir.path(), "先别合并。");
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    reads(&app, cx, "先别合并");
    app.window(cx, |w, cx| w.click("captain-input", cx));
    app.window(cx, |w, cx| w.click("captain-mic", cx));
    reads(&app, cx, "先别合并。");
}

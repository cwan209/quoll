//! What a press on a switch or a card does. The switch moves with the daemon's word, a moment
//! later; a failure is said in the strip.

use captain_client::CallOptions;
use gpui_kit::{App, AsyncApp};
use serde_json::json;

use super::switch;
use crate::app::{nav, strip};
use crate::t;
use crate::views::asks::card::{Act, Button, Card};
use crate::views::asks::held;
use crate::views::captain::mode;
use crate::views::{Call, failed};

/// Makes `call`; `label` names it when it does not work.
pub fn make(
    call: &Call,
    label: &'static str,
    after: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let opts = CallOptions {
        confirmed: call.confirmed,
        ..CallOptions::default()
    };
    let store = nav::store(cx);
    let reply = store.read(cx).call(call.method, &call.params, &opts, cx);
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        let reply = reply.await;
        cx.update(|cx| match reply {
            Ok(_) => after(cx),
            Err(e) => strip::failed(failed(label, &e), cx),
        });
    });
    strip::send(task, cx);
}

pub fn turn(id: &str, on: bool, cx: &mut App) {
    let label = if on {
        t!("打开", "Turn on")
    } else {
        t!("关掉", "Turn off")
    };
    make(&switch(id, on), label, |_| {}, cx);
}

/// Opens the page in a window to sign in. The answer comes once that window is closed, so nothing
/// waits for it here.
pub fn sign_in(id: &str, cx: &mut App) {
    let call = Call::new("lookout.signIn", json!({ "id": id }));
    let reply =
        nav::store(cx)
            .read(cx)
            .call(call.method, &call.params, &CallOptions::default(), cx);
    strip::say(
        t!(
            "登录窗口打开了，登录完关掉它就行",
            "A sign-in window is open; close it once you are in"
        ),
        cx,
    );
    cx.spawn(async move |cx| {
        if let Err(e) = reply.await {
            cx.update(|cx| strip::failed(failed(t!("登录", "Sign in"), &e), cx));
        }
    })
    .detach();
}

/// Presses button `b` of card `c` on the lookout's own page.
pub fn press(c: &Card, b: &Button, cx: &mut App) {
    match &b.act {
        Act::Call(send) => held::answer(c, send.clone(), None, cx),
        Act::Hand { words, done } => {
            held::answer(c, done.clone(), None, cx);
            mode::say(words.clone(), cx);
        }
        Act::SignIn(id) => sign_in(id, cx),
        _ => {}
    }
}

//! Tells the daemon while a cancelled task's page is open. The daemon archives those by itself, and
//! the page would close under the person reading it.

use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::{App, BorrowAppContext as _, Global};
use serde_json::json;

use super::nav;
use super::routes::Route;

/// The daemon waits 75 s for the next word (`tasks/put_away.rs`).
const EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Shown {
    /// The cancelled main task whose page, or that of a subtask, is open.
    root: Option<String>,
    /// Counts the changes, so that the word on the last one ends.
    turn: u64,
}

impl Global for Shown {}

/// Called by `nav::install`.
pub fn install(cx: &mut App) {
    cx.set_global(Shown::default());
    cx.observe(&nav::navigator(cx), |_, cx| look(cx)).detach();
    cx.observe(&nav::store(cx), |_, cx| look(cx)).detach();
}

fn cancelled_root(cx: &App) -> Option<String> {
    let nav = nav::navigator(cx);
    let Route::Task { id, .. } = nav.read(cx).current() else {
        return None;
    };
    let store = nav::store(cx);
    let d = store.read(cx).data();
    let root = d.node(d.root_of(id))?;
    (root.intent == "cancelled").then(|| root.id.clone())
}

fn look(cx: &mut App) {
    let root = cancelled_root(cx);
    if cx.global::<Shown>().root == root {
        return;
    }
    let turn = cx.update_global(|s: &mut Shown, _| {
        s.root.clone_from(&root);
        s.turn += 1;
        s.turn
    });
    let Some(id) = root else { return };
    cx.spawn(async move |cx| {
        loop {
            let said = cx.update(|cx| {
                (cx.global::<Shown>().turn == turn).then(|| {
                    let store = nav::store(cx);
                    let p = json!({ "id": id });
                    let opts = CallOptions::default();
                    store.read(cx).call("task.onScreen", &p, &opts, cx)
                })
            });
            let Some(said) = said else { return };
            // An older daemon does not know the call, and archives nothing by itself either.
            let _ = said.await;
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

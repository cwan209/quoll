//! Tells the daemon which cancelled tasks the person still has in hand: one whose page is open, or one
//! where a command runs in a shell of their own (⌘D). The daemon archives cancelled tasks by itself;
//! the page would close under the person reading it, and the command would lose its folder.

use std::collections::BTreeSet;
use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::{App, BorrowAppContext as _, Global};
use serde_json::json;

use super::nav;
use super::routes::Route;
use crate::store::model::Data;
use crate::views::task::shells;

/// The daemon waits 75 s for the next word (`tasks/put_away.rs`).
const EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Shown {
    /// The cancelled main tasks whose page, or that of a subtask, is open, and those with a shell.
    roots: BTreeSet<String>,
    /// Counts the changes, so that the word on the last ones ends.
    turn: u64,
}

impl Global for Shown {}

/// Called by `nav::install`.
pub fn install(cx: &mut App) {
    cx.set_global(Shown::default());
    cx.observe(&nav::navigator(cx), |_, cx| look(cx)).detach();
    cx.observe(&nav::store(cx), |_, cx| look(cx)).detach();
}

fn open_task(cx: &App) -> Option<String> {
    match nav::navigator(cx).read(cx).current() {
        Route::Task { id, .. } => Some(id.clone()),
        _ => None,
    }
}

fn cancelled_root(d: &Data, id: &str) -> Option<String> {
    let root = d.node(d.root_of(id))?;
    (root.intent == "cancelled").then(|| root.id.clone())
}

/// Of the page's task and `more`, the main tasks that are cancelled.
fn cancelled(more: Vec<String>, cx: &App) -> BTreeSet<String> {
    let store = nav::store(cx);
    let d = store.read(cx).data();
    let tasks = open_task(cx).into_iter().chain(more);
    tasks.filter_map(|id| cancelled_root(d, &id)).collect()
}

fn look(cx: &mut App) {
    // What ran in an archived task's folder went on unseen until some page was opened.
    let d = nav::store(cx).read(cx).data();
    if d.loaded && d.connected {
        shells::prune(cx);
    }
    // With every shell, also one at its prompt: a command may start there before the next look.
    let with_shell = shells::tasks(false, cx);
    let roots = cancelled(with_shell, cx);
    if cx.global::<Shown>().roots == roots {
        return;
    }
    let turn = cx.update_global(|s: &mut Shown, _| {
        s.roots.clone_from(&roots);
        s.turn += 1;
        s.turn
    });
    if roots.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        while cx.update(|cx| cx.global::<Shown>().turn == turn) {
            let calls = cx.update(|cx| {
                let at_work = shells::tasks(true, cx);
                let store = nav::store(cx);
                let say = |id| {
                    let p = json!({ "id": id });
                    let opts = CallOptions::default();
                    store.read(cx).call("task.onScreen", &p, &opts, cx)
                };
                cancelled(at_work, cx)
                    .into_iter()
                    .map(say)
                    .collect::<Vec<_>>()
            });
            for said in calls {
                // An older daemon does not know the call, and archives nothing by itself either.
                let _ = said.await;
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

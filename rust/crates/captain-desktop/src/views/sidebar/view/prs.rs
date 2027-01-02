//! The line under a main task that says how its PRs stand: reading them, and drawing it. What it
//! says is [`super::super::prs`]'s.

use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, Global, SharedString, Task, TestSupportExt as _, div};
use serde_json::json;

use super::super::prs::{Known, Line};
use super::{Sidebar, sized};
use crate::store::model::{Data, Node};
use crate::ui::parts::whole;
use crate::ui::tone::Tone;
use crate::views::task::prs_view::picture;

/// How tall the line is, and its words.
pub(super) const HIGH: f32 = 18.;
const WORDS: f32 = 12.;
/// Working agents make news many times a second, and nearly none of it is about a PR.
const REST: Duration = Duration::from_secs(2);
/// The daemon asks GitHub about as often.
const LOOK: Duration = Duration::from_secs(30);

/// The PRs as last read, for the other views that name them.
#[derive(Debug)]
pub struct Latest(pub Known);

impl Global for Latest {}

#[derive(Default)]
pub(super) struct TaskPrs {
    pub(super) known: Known,
    /// The news they were last read at.
    at: Option<u64>,
    reading: Option<Task<()>>,
    clock: Option<Task<()>>,
}

fn news(d: &Data) -> u64 {
    // A new PR comes with a subscription; "task" is a note about one, or a subtask's title.
    ["source", "subscription", "ask", "run", "task"]
        .into_iter()
        .map(|kind| d.news(kind))
        .sum()
}

impl Sidebar {
    pub(super) fn look_at_prs(&mut self, cx: &mut Context<Self>) {
        self.prs.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let looked = this.update(cx, |this, cx| {
                    this.store.update(cx, crate::store::Store::look_at_prs);
                    this.read_parts(true, cx);
                });
                if looked.is_err() {
                    return;
                }
            }
        }));
    }

    /// Reads the PRs of all tasks again if something may have moved, once in a while at most.
    pub(super) fn read_prs(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let now = news(store.data());
        if self.prs.reading.is_some() || !store.data().connected || self.prs.at == Some(now) {
            return;
        }
        self.prs.at = Some(now);
        let got = store.call("task.allPrs", &json!({}), &CallOptions::default(), cx);
        self.prs.reading = Some(cx.spawn(async move |this, cx| {
            // What is up stays up when the daemon does not answer; an older one has no such call.
            if let Ok(v) = got.await {
                let _ = this.update(cx, |this, cx| {
                    let known = Known::read(&v);
                    if this.prs.known != known {
                        let marks = known.deliveries();
                        cx.set_global(Latest(known.clone()));
                        this.prs.known = known;
                        this.store.update(cx, |s, cx| s.set_deliveries(marks, cx));
                        this.sort_done(cx);
                        this.read_parts(false, cx);
                        cx.notify();
                    }
                });
            }
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                this.prs.reading = None;
                this.read_prs(cx);
            });
        }));
    }

    /// None under a subtask, whose PR is at the end of its row, and none under one that is over and
    /// folded away at the bottom.
    pub(super) fn pr_line(&self, d: &Data, n: &Node, depth: usize) -> Option<Line> {
        (depth == 0 && !self.rows.done.ids.contains(&n.id))
            .then(|| self.prs.known.line(d, &n.id))
            .flatten()
            .map(|l| {
                if n.display_state == "done" {
                    l.of_finished()
                } else {
                    l
                }
            })
    }
}

pub(super) fn draw(
    id: &str,
    line: Line,
    left: f32,
    cx: &App,
) -> impl StatefulInteractiveElement + Styled + IntoElement + use<> {
    let label = SharedString::from(line.text.clone());
    let colours_only = line.said.is_none();
    let marks = (line.marks.into_iter())
        .map(|(shape, tone)| picture(shape, tone, cx).size(sized(WORDS + 1.)));
    let dot = (line.said.is_some() && line.which.is_some()).then(|| {
        let muted = Tone::Muted.hsla(cx);
        div().flex_none().ml(sized(4.)).text_color(muted).child("·")
    });
    let which = line.which.map(|(which, tone)| {
        div()
            .flex_none()
            .ml(sized(5.))
            .text_color(tone.hsla(cx))
            .child(which)
    });
    let said = line.said.map(|(said, tone)| {
        div()
            .min_w_0()
            .ml(sized(4.))
            .truncate()
            .text_color(tone.hsla(cx))
            .child(said)
    });
    h_flex()
        .id(SharedString::from(format!("task-prs-{id}")))
        .test_support()
        .aria_label(label)
        // What the colours mean, for who does not know them.
        .when(colours_only, |l| l.tooltip(whole(line.text)))
        .h(sized(HIGH))
        .pl(sized(left))
        .text_size(sized(WORDS))
        .line_height(sized(HIGH))
        .child(h_flex().flex_none().gap(sized(2.)).children(marks))
        .children(which)
        .children(dot)
        .children(said)
}

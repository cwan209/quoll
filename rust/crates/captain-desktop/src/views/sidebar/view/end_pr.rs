//! The PR at the end of a subtask's row: reading what went into which, and drawing it. What it says
//! is [`super::super::subtask_prs`]'s.

use captain_client::CallOptions;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, FontWeight, SharedString, Task, TestSupportExt as _, Window, div};

use super::super::subtask_prs::{End, Parts, To, done, end};
use super::tasks::{GAP, META, measure};
use super::{Sidebar, sized};
use crate::app::nav;
use crate::app::routes::{Route, TaskTab};
use crate::store::model::Node;
use crate::ui::parts::whole;
use crate::ui::tone::Tone;
use crate::views::task::files::diff_call;
use crate::views::task::prs_view::picture;

const ICON: f32 = 13.;
const BESIDE: f32 = 3.;

#[derive(Default)]
pub(super) struct TaskParts {
    known: Parts,
    reading: Option<Task<()>>,
}

impl Sidebar {
    /// Asks git, one task at a time, which subtasks on screen are in the PR of a task above them;
    /// `again` for those that were not merged when it was asked before.
    pub(super) fn read_parts(&mut self, again: bool, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let d = store.data();
        if self.parts.reading.is_some() || !d.connected {
            return;
        }
        let open = self.rows.open(d);
        let Some(id) = (self.parts.known).next(d, &self.prs.known, &open, again) else {
            return;
        };
        let (call, now) = (diff_call(&id), done(d, &id));
        let got = store.call(call.method, &call.params, &CallOptions::default(), cx);
        self.parts.reading = Some(cx.spawn(async move |this, cx| {
            let got = got.await.ok();
            let _ = this.update(cx, |this, cx| {
                this.parts.known.read(&id, now, got.as_ref());
                this.parts.reading = None;
                cx.notify();
                this.read_parts(false, cx);
            });
        }));
    }

    /// The PR for the end of a subtask's row, `room` wide with the `least` of its name, and how much
    /// of that it takes.
    pub(super) fn end_pr(
        &self,
        n: &Node,
        (room, least): (f32, f32),
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<(End, f32)> {
        let d = self.store.read(cx).data();
        n.parent_id.as_ref()?;
        let end = end(d, &self.prs.known, &self.parts.known, n)?;
        let icon = end.shape.map_or(0., |_| ICON + BESIDE);
        let wide = icon + measure(&end.which, META, FontWeight::NORMAL, window) + GAP;
        (room - wide >= least).then_some((end, wide))
    }

    pub(super) fn draw_end(id: &str, end: End, cx: &Context<Self>) -> AnyElement {
        let hover = Tone::Selected.hsla(cx);
        let icon = (end.shape).map(|s| picture(s, end.colour, cx).size(sized(ICON)));
        let mark = h_flex()
            .id(SharedString::from(format!("task-pr-{id}")))
            .test_support()
            .aria_label(SharedString::from(end.text.clone()))
            .tooltip(whole(end.text))
            .flex_none()
            .gap(sized(BESIDE))
            .text_size(sized(META))
            .text_color(end.colour.hsla(cx))
            .children(icon)
            .child(div().child(end.which));
        let task = id.to_owned();
        match end.to {
            To::List => Self::opens_prs(id, mark, cx).into_any_element(),
            to => mark
                .cursor_pointer()
                .rounded_sm()
                .hover(|s| s.bg(hover))
                .on_click(move |_, _, cx| {
                    // The row under it goes to the task's page.
                    cx.stop_propagation();
                    if let To::GitHub(url) = &to {
                        cx.open_url(url);
                    } else {
                        let (id, tab) = (task.clone(), TaskTab::Code);
                        nav::go(Route::Task { id, tab }, cx);
                    }
                })
                .into_any_element(),
        }
    }
}

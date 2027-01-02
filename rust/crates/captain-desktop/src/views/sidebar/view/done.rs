//! 已完成 · N: the line at the bottom of the task list that the finished main tasks are folded under
//! (Luke 12/29: "默认把完成的放在下面折叠怎么样"). One that needs the person, that finished since they
//! last looked, or that has a PR still open stays among the others.

use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, SharedString, TestSupportExt as _, radians};

use super::super::kept;
use super::super::rollup::Rollup;
use super::super::rows::{DONE, DONE_TREE};
use super::{Sidebar, sized};
use crate::app::routes::Route;
use crate::tf;
use crate::ui::tone::Tone;
use crate::views::status::Status;

impl Sidebar {
    /// The page changes: what finished on the one that is left was seen there.
    pub(super) fn turn_page(&mut self, to: Route, cx: &Context<Self>) {
        let d = self.store.read(cx).data();
        let root = match to {
            Route::Task { id, .. } => Some(d.root_of(&id).to_owned()),
            _ => None,
        };
        if self.page.as_ref().map(|(id, _)| id) == root.as_ref() {
            return;
        }
        if let Some((left, _)) = self.page.take() {
            self.unseen.seen(&left);
        }
        self.page = root.map(|id| {
            let new = self.unseen.is_new(&id);
            (id, new)
        });
    }

    /// Finds which main tasks are finished, and keeps what the person has seen of them.
    pub(super) fn sort_done(&mut self, cx: &mut Context<Self>) {
        let d = self.store.read(cx).data();
        let below = Rollup::new(d);
        let stays = |id: &str| {
            self.prs.known.is_open(id)
                || self.unseen.is_new(id)
                || matches!(&self.page, Some((on, true)) if on == id)
        };
        // After a night's sleep the daemon is asked again first.
        if self.regroup && d.loaded && d.connected {
            self.regroup = false;
            self.rows.regroup(d);
        }
        self.rows.done.ids = (d.top_level())
            .filter(|n| below.kept(d, n) == Status::Done && !stays(&n.id))
            .map(|n| n.id.clone())
            .collect();
        self.rows.done.on = self.page.as_ref().map(|(id, _)| id.clone());
        self.keep_done(cx);
    }

    fn keep_done(&self, cx: &mut Context<Self>) {
        if self.unseen.is_seeded() {
            kept::save(self.rows.done.open, self.unseen.all_seen(), cx);
        }
    }

    pub(super) fn done_line(&self, y: f32, cx: &Context<Self>) -> AnyElement {
        let count = self.rows.done.ids.len();
        let label = SharedString::from(tf!("已完成 · {count}", "Done · {count}"));
        let turned = self.shares.get(DONE_TREE).copied().unwrap_or(0.);
        h_flex()
            .id("sidebar-done")
            .test_support()
            .aria_label(label.clone())
            .absolute()
            .left_0()
            .w_full()
            .top(sized(y))
            .h(sized(DONE))
            .px(sized(10.))
            .rounded_md()
            .cursor_pointer()
            .text_size(sized(12.))
            .text_color(Tone::Muted.hsla(cx))
            .hover(|s| s.bg(Tone::Selected.hsla(cx).opacity(0.5)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.rows.done.open = !this.rows.done.open;
                this.keep_done(cx);
                cx.notify();
            }))
            .child(gpui_kit::div().flex_1().child(label))
            .child(
                h_flex().justify_center().w(sized(18.)).child(
                    Icon::new(IconName::ChevronRight)
                        .size(sized(12.))
                        .rotate(radians(turned * std::f32::consts::FRAC_PI_2)),
                ),
            )
            .into_any_element()
    }
}

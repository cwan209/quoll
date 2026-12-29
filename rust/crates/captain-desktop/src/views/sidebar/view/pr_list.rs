//! The list of a main task's PRs, beside the line that says how they stand: a press on the line
//! opens it, over the page (Luke picked it 12/29). A press outside, Esc or another page closes it.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Entity, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, SharedString,
    TestSupportExt as _, Window, anchored, deferred, div, point, px, rems,
};

use super::Sidebar;
use crate::t;
use crate::ui::tone::Tone;
use crate::views::task::prs_view::PrStrip;

/// How wide it is (rems), and how far from the sidebar and the edges of the window.
const WIDE: f32 = 27.;
const GAP: f32 = 6.;
/// From the pointer up to the top of the list, so that its first row is beside the line.
const RISE: f32 = 24.;

pub(super) struct Open {
    task: String,
    list: Entity<PrStrip>,
    at: Point<Pixels>,
    focus: FocusHandle,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
}

#[derive(Default)]
pub(super) struct PrList {
    open: Option<Open>,
    /// The task whose list the press under way closed.
    shut: Option<String>,
    /// That press was on the line of the same task: it is no wish to open the list again.
    again: bool,
}

impl Sidebar {
    /// `line` opens the list of `id`'s PRs and closes it again.
    pub(super) fn opens_prs<E>(id: &str, line: E, cx: &Context<Self>) -> E
    where
        E: StatefulInteractiveElement + Styled,
    {
        let (task, down) = (id.to_owned(), id.to_owned());
        let hover = Tone::Selected.hsla(cx);
        line.cursor_pointer()
            .rounded_sm()
            .hover(|s| s.bg(hover))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    this.pr_list.again = this.pr_list.shut.as_ref() == Some(&down);
                }),
            )
            .on_click(
                cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                    // The row under it goes to the task's page.
                    cx.stop_propagation();
                    if !std::mem::take(&mut this.pr_list.again) {
                        this.open_prs(&task, ev.position().y, window, cx);
                    }
                }),
            )
    }

    fn open_prs(&mut self, task: &str, y: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let list = cx.new(|cx| PrStrip::beside(store, task.to_owned(), cx));
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        window.focus(&focus, cx);
        // The list of tasks has the sidebar's padding around it.
        let right = self.room.width + window.rem_size() + px(GAP);
        self.pr_list.open = Some(Open {
            task: task.to_owned(),
            list,
            at: point(right, y - px(RISE)),
            focus,
            before,
        });
        cx.notify();
    }

    /// Something happened: the open list reads again.
    pub(super) fn refresh_prs(&self, cx: &mut Context<Self>) {
        if let Some(open) = &self.pr_list.open {
            open.list.update(cx, |l, cx| l.follow(true, cx));
        }
    }

    /// Without giving the keyboard back: another page takes it.
    pub(super) fn drop_prs(&mut self) {
        self.pr_list.open = None;
    }

    fn close_prs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.pr_list.open.take() else {
            return;
        };
        if let Some(before) = open
            .before
            .filter(|_| open.focus.contains_focused(window, cx))
        {
            window.focus(&before, cx);
        }
        self.pr_list.shut = Some(open.task);
        cx.notify();
        // After the press that closed it was handed on to what is under it.
        let this = cx.weak_entity();
        window.defer(cx, move |_, cx| {
            let _ = this.update(cx, |this, _| this.pr_list.shut = None);
        });
    }

    pub(super) fn draw_prs(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let open = self.pr_list.open.as_ref()?;
        let panel = div()
            .id("sidebar-prs")
            .test_support()
            .aria_label(SharedString::from(t!("PR 列表", "Pull requests")))
            .track_focus(&open.focus)
            .occlude()
            .w(rems(WIDE))
            .p_1p5()
            .rounded_lg()
            .border_1()
            .border_color(Tone::Muted.hsla(cx).opacity(0.5))
            .bg(Tone::Background.hsla(cx))
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_prs(window, cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_prs(window, cx);
                }
            }))
            .child(open.list.clone());
        let panel = anchored()
            .position(open.at)
            .snap_to_window_with_margin(px(GAP))
            .child(panel);
        Some(deferred(panel).into_any_element())
    }
}

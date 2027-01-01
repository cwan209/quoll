//! Where the pages a main task is based on stand on its overview: in a column of their own at the
//! right, where the window has room for one.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, ScrollHandle, TestSupportExt as _, div, px};

use crate::store::Store;
use crate::ui::scroll;
use crate::ui::tone::Tone;
use crate::views::task::related_view::RelatedLinks;

const WIDTH: f32 = 330.;

/// A window narrower than this has them under what was made: the page's own text would get too
/// narrow between the sidebar and the column.
pub const ROOM: f32 = 1180.;

pub struct Links {
    task: String,
    view: Entity<RelatedLinks>,
    scroll: ScrollHandle,
}

impl Links {
    /// Those of the main task `main`, or none.
    pub fn follow(
        shown: &mut Option<Self>,
        store: &Entity<Store>,
        main: Option<&str>,
        cx: &mut App,
    ) {
        if shown.as_ref().map(|l| &*l.task) == main {
            return;
        }
        *shown = main.map(|task| Self {
            task: task.to_owned(),
            view: cx.new(|cx| RelatedLinks::new(store.clone(), task.to_owned(), cx)),
            scroll: ScrollHandle::new(),
        });
    }
}

/// The column beside the page, or else what goes into the page itself.
pub fn place(
    links: Option<&Links>,
    beside: bool,
    cx: &App,
) -> (Option<AnyElement>, Option<AnyElement>) {
    let Some(l) = links else { return (None, None) };
    let view = l.view.clone();
    if !beside {
        let under = div().id("overview-links-under").test_support().child(view);
        return (None, Some(under.into_any_element()));
    }
    let list = div().id("overview-links-list").px_3().py_5().child(view);
    let column = div()
        .id("overview-links")
        .test_support()
        .flex_none()
        .w(px(WIDTH))
        .h_full()
        .border_l_1()
        .border_color(Tone::Border.hsla(cx))
        .child(scroll::page(&l.scroll, list));
    (Some(column.into_any_element()), None)
}

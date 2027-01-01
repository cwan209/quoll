//! The 看着 group under the tasks in the sidebar: one row with a switch each. It is there only once
//! Quoll keeps an eye on something.

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, Rems, SharedString, TestSupportExt as _, Window, div, px,
};

use super::needs;
use super::toggle::toggle;
use crate::app::nav;
use crate::app::routes::Route;
use crate::store::model::Watched;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::captain::mode;
use crate::{t, tf};

const HEADING: f32 = 42.;
const ROW: f32 = 38.;
/// The line that says what it needs.
const UNDER: f32 = 18.;

fn high(w: &Watched) -> f32 {
    ROW + needs(w).map_or(0., |_| UNDER)
}

/// How much room the group takes.
#[must_use]
pub fn height(all: &[Watched]) -> f32 {
    if all.is_empty() {
        return 0.;
    }
    HEADING + all.iter().map(high).sum::<f32>()
}

/// Under Quoll's words about it: what it calls for, and its switch.
#[must_use]
pub fn in_chat(at: &str, w: &Watched, cx: &App) -> AnyElement {
    let l = &w.lookout;
    let id = l.id.clone();
    h_flex()
        .id(SharedString::from(format!("{at}-card-{id}")))
        .test_support()
        .aria_label(SharedString::from(l.name.clone()))
        .mt_1()
        .w_full()
        .max_w(px(560.))
        .items_start()
        .gap_4()
        .px_4()
        .py_3()
        .rounded_lg()
        .border_1()
        .border_color(Tone::Border.hsla(cx))
        .bg(Tone::Surface.hsla(cx))
        .cursor_pointer()
        .on_click(move |_, _, cx| nav::go(Route::Lookout { id: id.clone() }, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.name.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(Tone::Muted.hsla(cx))
                        .whitespace_normal()
                        .child(tf!("叫你：{}", "Calls you: {}", l.call_when)),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("{at}-side-{}", l.id)))
                .flex_none()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(toggle(at, w, cx)),
        )
        .into_any_element()
}

fn row(w: &Watched, route: &Route, sized: fn(f32) -> Rems, cx: &App) -> AnyElement {
    let l = &w.lookout;
    let here = matches!(route, Route::Lookout { id } if *id == l.id);
    let id = l.id.clone();
    let grey = Tone::Selected.hsla(cx);
    h_flex()
        .id(SharedString::from(format!("lookout-{id}")))
        .test_support()
        .aria_label(SharedString::from(l.name.clone()))
        .h(sized(high(w)))
        .px(sized(10.))
        .gap(sized(9.))
        .rounded_md()
        .cursor_pointer()
        .when(here, |d| d.bg(grey))
        .hover(move |d| d.bg(if here { grey } else { grey.opacity(0.5) }))
        .on_click(move |_, _, cx| nav::go(Route::Lookout { id: id.clone() }, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(sized(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .when(!l.on, |d| d.text_color(Tone::Muted.hsla(cx)))
                        .child(l.name.clone()),
                )
                .children(needs(w).map(|words| {
                    div()
                        .text_size(sized(12.))
                        .text_color(Tone::Waiting.hsla(cx))
                        .child(words)
                })),
        )
        .child(
            // The row opens the page, its switch does not.
            div()
                .id(SharedString::from(format!("lookout-{}-side", l.id)))
                .flex_none()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(toggle("sidebar-switch", w, cx).small()),
        )
        .into_any_element()
}

/// The heading and the rows, `height` high.
pub fn group(
    all: &[Watched],
    route: &Route,
    sized: fn(f32) -> Rems,
    _: &Window,
    cx: &App,
) -> Option<AnyElement> {
    if all.is_empty() {
        return None;
    }
    let more = parts::icon(
        "lookout-new",
        Glyph::Plus,
        t!("再看着一个", "Keep an eye on something else"),
        cx,
    );
    Some(
        v_flex()
            .id("lookouts")
            .test_support()
            .w_full()
            .child(
                h_flex()
                    .h(sized(HEADING))
                    .pt_3()
                    .pl(sized(10.))
                    .pr(sized(2.))
                    .text_xs()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(div().flex_1().child(t!("看着", "Keeping an eye on")))
                    .child(more.xsmall().on_click(|_, _, cx| {
                        mode::write(t!("帮我看着 ", "Keep an eye on ").to_owned(), cx);
                    })),
            )
            .children(all.iter().map(|w| row(w, route, sized, cx)))
            .into_any_element(),
    )
}

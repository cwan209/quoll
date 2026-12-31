//! The notes on diagrams that wait above the input box, each with its number, what it is about and a
//! ✕. They go with the next message (`ui::diagram::notes` has the text).

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, FontWeight, SharedString, TestSupportExt as _, div, px};

use crate::t;
use crate::ui::diagram::notes::{Note, Notes};
use crate::ui::diagram::regions::shown;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;

pub fn render(notes: &Entity<Notes>, cx: &App) -> Option<AnyElement> {
    let items = notes.read(cx).items();
    let rows: Vec<AnyElement> = (items.iter().enumerate())
        .map(|(i, n)| row(i, n, notes, cx))
        .collect();
    let all = v_flex().id("captain-notes").test_support().w_full();
    (!rows.is_empty()).then(|| all.mb_2().gap_1().children(rows).into_any_element())
}

fn row(i: usize, note: &Note, notes: &Entity<Notes>, cx: &App) -> AnyElement {
    let blue = Tone::Series(0).hsla(cx);
    let notes = notes.clone();
    h_flex()
        .id(SharedString::from(format!("captain-note-{i}")))
        .test_support()
        .aria_label(SharedString::from(format!(
            "{} {}",
            shown(&note.what),
            note.words
        )))
        .w_full()
        .px_2()
        .py_1()
        .gap_2()
        .rounded_md()
        .bg(blue.opacity(0.14))
        .text_sm()
        .child(
            div()
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(blue)
                .text_color(Tone::Background.hsla(cx))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .child((i + 1).to_string()),
        )
        .child(
            div()
                .flex_none()
                .max_w_1_2()
                .truncate()
                .text_color(blue)
                .child(SharedString::from(shown(&note.what).to_owned())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(note.words.clone())),
        )
        .child(
            parts::icon(
                SharedString::from(format!("captain-note-remove-{i}")),
                Glyph::Close,
                t!("去掉", "Remove"),
                cx,
            )
            .xsmall()
            .on_click(move |_, _, cx| {
                notes.update(cx, |n, cx| {
                    n.remove(i);
                    cx.notify();
                });
            }),
        )
        .into_any_element()
}

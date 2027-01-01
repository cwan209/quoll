//! The list at the top of the page of what the agents decided by themselves, and the same words at
//! the lines that do it. Part of [`super::Stack`].

use gpui_kit::component::diff::{DiffAnnotation, DiffLinePosition, DiffLineRange, DiffSide};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, MouseButton, SharedString, TestSupportExt as _, WeakEntity,
    Window, div, px,
};

use super::super::choices::Look;
use super::super::stack::{self, key};
use super::{Asks, Stack};
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::{t, tf};

/// Element id of the words at a line.
pub(super) const LOOK: &str = "look:";
/// Lines kept in sight over the one gone to, past the bars that stay at the top.
const OVER: u32 = 4;

impl Stack {
    fn looks(&self) -> impl Iterator<Item = &Look> {
        self.items.iter().flat_map(|i| &i.looks)
    }

    pub(super) fn look_marks(&self) -> Vec<DiffAnnotation> {
        self.looks()
            .filter_map(|l| {
                let k = key(&l.task, &l.path);
                self.item(&k)?;
                let at = DiffLinePosition::new(k, DiffSide::Modified, l.line? as usize);
                Some(DiffAnnotation::line(format!("{LOOK}{}", l.n), at))
            })
            .collect()
    }

    fn go_to_look(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(l) = self.looks().find(|l| l.n == n).cloned() else {
            return;
        };
        self.go(&l.task, &l.path, cx);
        if let Some(line) = l.line {
            let k = key(&l.task, &l.path);
            self.state.update(cx, |s, cx| {
                // The line itself first: that unfolds it.
                for line in [line, line.saturating_sub(OVER).max(1)] {
                    let at = DiffLinePosition::new(k.clone(), DiffSide::Modified, line as usize);
                    s.scroll_to_line(at, cx);
                }
            });
        }
        cx.emit(Asks::At(l.task, l.path));
    }

    /// Opens the box, with `words` in it, for a comment on these lines, which are under the page's own name for the file.
    pub(super) fn write_on(
        &mut self,
        range: &DiffLineRange,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.item(range.path()).cloned() else {
            return;
        };
        let range = stack::plain_range(range, &item.file.path);
        let text = item.text.unwrap_or_default();
        let here = self.notes_of(&item.task).clone();
        // One box at a time: the words in another are kept as a comment not sent.
        for n in self.all_notes().filter(|n| **n != here) {
            n.update(cx, |n, cx| {
                n.leave(cx);
            });
        }
        here.update(cx, |n, cx| n.comment_on(&range, &text, words, window, cx));
    }

    /// The words under the line.
    pub(super) fn look_card(&self, id: &str, this: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let n = id.strip_prefix(LOOK).and_then(|n| n.parse().ok());
        let Some(l) = self.looks().find(|l| Some(l.n) == n).cloned() else {
            return div().into_any_element();
        };
        let (this, k) = (this.clone(), key(&l.task, &l.path));
        let line = l.line.unwrap_or_default() as usize;
        // What else it could do is what they most likely want: a few words changed and it is sent.
        let wish = match l.instead.as_str() {
            "" => String::new(),
            other => tf!("改成：{}", "Change it to: {}", other),
        };
        let change = parts::secondary(
            SharedString::from(format!("code-look-change-{}", l.n)),
            t!("让它改", "Change it"),
            cx,
        )
        .small()
        .on_click(move |_, window, cx| {
            let at = DiffLineRange::new(k.clone(), DiffSide::Modified, line, line);
            let _ = this.update(cx, |this, cx| this.write_on(&at, &wish, window, cx));
        });
        h_flex()
            .id(SharedString::from(format!("code-look-at-{}", l.n)))
            .test_support()
            .aria_label(l.what.clone())
            .font_family(cx.theme().font_family.clone())
            // A press here is not one on the diff, which would start selecting lines.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .max_w(px(680.))
            .my_1()
            .px_3()
            .py_2()
            .gap_3()
            .items_start()
            .border_l_2()
            .border_color(Tone::Caution.hsla(cx))
            .bg(Tone::Background.hsla(cx))
            .child(number(l.n, cx))
            .child(
                // Under the words: side by side there is half the page for both.
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_start()
                    .child(words(&l, cx))
                    .child(change),
            )
            .into_any_element()
    }
}

/// Over the list.
pub(super) fn heading(cx: &App) -> AnyElement {
    h_flex()
        .id("code-looks")
        .test_support()
        .aria_label(t!("先看几处", "Look here first"))
        .gap_2()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("先看几处", "Look here first")),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(Tone::Muted.hsla(cx))
                .child(t!(
                    "你没说过、agent 自己定的，可能没列全",
                    "Decided by the agents without asking you; there may be more"
                )),
        )
        .into_any_element()
}

/// The list: a press goes to the line.
pub(super) fn list(looks: &[Look], this: &WeakEntity<Stack>, cx: &App) -> AnyElement {
    let hover = Tone::Selected.hsla(cx);
    v_flex()
        .w_full()
        .py_1()
        .font_family(cx.theme().font_family.clone())
        .children(looks.iter().map(|l| {
            let (this, n) = (this.clone(), l.n);
            let name = l.path.rsplit('/').next().unwrap_or(&l.path);
            let place = match l.line {
                Some(line) => format!("{name}:{line}"),
                None => name.to_owned(),
            };
            h_flex()
                .id(SharedString::from(format!("code-look-{n}")))
                .test_support()
                .aria_label(tf!("{}，在 {}", "{}, in {}", l.what, place))
                .w_full()
                .px_3()
                .py_1()
                .gap_3()
                .items_start()
                .cursor_pointer()
                .hover(|d| d.bg(hover))
                .child(number(n, cx))
                .child(div().flex_1().min_w_0().child(words(l, cx)))
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .font_family(crate::ui::mono(cx))
                        .text_color(Tone::Muted.hsla(cx))
                        .child(place),
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.go_to_look(n, cx));
                })
        }))
        .into_any_element()
}

fn number(n: usize, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .w(px(14.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Tone::Caution.hsla(cx))
        .child(n.to_string())
}

fn words(l: &Look, cx: &App) -> impl IntoElement + use<> {
    v_flex()
        .text_sm()
        .child(div().child(l.what.clone()))
        .children((!l.instead.is_empty()).then(|| {
            div()
                .text_color(Tone::Muted.hsla(cx))
                .child(tf!("也可以：{}", "Or: {}", l.instead))
        }))
}

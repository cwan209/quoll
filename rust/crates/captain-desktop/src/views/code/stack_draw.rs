//! How the page of all files looks: each file's bar, what stands in for lines that cannot be
//! shown, and the comments. Part of [`super::Stack`].

use std::path::Path;

use gpui_kit::component::diff::{Diff, DiffHunkSeparator};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, TestSupportExt as _, WeakEntity, Window, div, px, relative,
};

use super::super::fold::folds;
use super::super::inner::named;
use super::super::model::{FileStatus, binary};
use super::super::stack::{Item, squares};
use super::super::{flipped, stack};
use super::{Asks, CUT, Stack, WARNING};
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::reader::file::is_markdown;
use crate::views::task::files::is_picture;
use crate::{t, tf};

/// A picture's place on the page; its own view scrolls and enlarges it.
const PICTURE: f32 = 420.;

impl Stack {
    /// The bar over a file: its name, how much of it changed, and what can be done with it.
    fn bar(this: &WeakEntity<Self>, item: &Item, open: bool, cx: &App) -> AnyElement {
        let f = &item.file;
        let name = match f.old_path.as_ref().filter(|old| **old != f.path) {
            Some(old) => format!("{old} → {}", f.path),
            None => f.path.clone(),
        };
        let k = item.key();
        let text = item.text.as_deref().unwrap_or_default();
        let kind = match f.status {
            FileStatus::Added | FileStatus::Untracked => Some(t!("新文件", "New")),
            FileStatus::Deleted => Some(t!("删掉了", "Deleted")),
            _ => None,
        };
        let id = |what: &str| gpui_kit::SharedString::from(format!("{what}-{k}"));
        let alone = if is_markdown(Path::new(&f.path)) {
            Some((Glyph::Library, t!("排好版看", "Read it as a document")))
        } else if named(&f.path) {
            Some((Glyph::Split, t!("按 diff 看", "Read it as a diff")))
        } else {
            None
        };
        let alone = alone.filter(|_| f.status != FileStatus::Deleted);
        h_flex()
            .id(id("code-file"))
            .test_support()
            .aria_label(name.clone())
            .w_full()
            .min_w_0()
            .gap_2()
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(crate::ui::mono(cx))
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .children(kind.map(|k| {
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(Tone::Muted.hsla(cx))
                            .child(k)
                    })),
            )
            .children(changed(item, cx))
            .children(folds(text).then(|| {
                let (glyph, name) = if open {
                    (
                        Glyph::CloseAll,
                        t!("折起没改的行", "Fold the unchanged lines"),
                    )
                } else {
                    (Glyph::OpenAll, t!("展开整个文件", "Show the whole file"))
                };
                let (this, k) = (this.clone(), k.clone());
                parts::icon(id("code-unfold"), glyph, name, cx)
                    .small()
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.unfold(&k, cx));
                    })
            }))
            .children(alone.map(|(glyph, name)| {
                let (this, path) = (this.clone(), f.path.clone());
                parts::icon(id("code-alone"), glyph, name, cx)
                    .small()
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |_, cx| cx.emit(Asks::Alone(path.clone())));
                    })
            }))
            .into_any_element()
    }

    /// In the place of a file's lines when it has none to show.
    fn instead(&self, item: &Item, this: &WeakEntity<Self>, cx: &mut App) -> AnyElement {
        let k = item.key();
        let words = |text: &'static str, cx: &App| {
            div()
                .px_3()
                .py_2()
                .text_sm()
                .text_color(Tone::Muted.hsla(cx))
                .child(text)
                .into_any_element()
        };
        if item.file.binary {
            if is_picture(&item.file.path) && item.file.status != FileStatus::Deleted {
                match self.pictures.get(&k) {
                    Some(Some(p)) => {
                        return div()
                            .w_full()
                            .h(px(PICTURE))
                            .child(p.draw())
                            .into_any_element();
                    }
                    Some(None) => {}
                    None => {
                        let this = this.clone();
                        cx.defer(move |cx| {
                            let _ = this.update(cx, |this, cx| this.find_picture(k, cx));
                        });
                    }
                }
            }
            return words(binary(), cx);
        }
        let same = item.file.additions.unwrap_or(0) + item.file.deletions.unwrap_or(0) == 0;
        if same {
            return words(
                t!("只改了名字或权限", "Only its name or its mode changed"),
                cx,
            );
        }
        if item.cut {
            return words(
                t!(
                    "这个文件的行太长，这里显示不了，请在编辑器里看",
                    "This file's lines are too long to show here: see them in the editor"
                ),
                cx,
            );
        }
        let asked = self.asked.contains(&k);
        let (this, path) = (this.clone(), item.file.path.clone());
        h_flex()
            .px_3()
            .py_2()
            .gap_3()
            .text_sm()
            .text_color(Tone::Muted.hsla(cx))
            .child(if asked {
                t!("正在读取…", "Loading…")
            } else {
                t!("这个文件的改动很长", "This file's changes are long")
            })
            .children((!asked).then(|| {
                let id = gpui_kit::SharedString::from(format!("code-load-{k}"));
                parts::secondary(id, t!("显示", "Show"), cx)
                    .small()
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.asked.insert(k.clone());
                            cx.emit(Asks::Text(path.clone()));
                            cx.notify();
                        });
                    })
            }))
            .into_any_element()
    }
}

/// `+9 −2` and five squares in the same share.
fn changed(item: &Item, cx: &App) -> Option<impl IntoElement + use<>> {
    let (added, removed) = (item.file.additions?, item.file.deletions?);
    let (green, red) = squares(added, removed);
    let (green_tone, red_tone) = (Tone::Success.hsla(cx), Tone::Failed.hsla(cx));
    let empty = Tone::Selected.hsla(cx);
    Some(
        h_flex()
            .flex_none()
            .gap_2()
            .text_xs()
            .child(
                h_flex()
                    .gap_1()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(format!("+{added}"))
                    .child(format!("−{removed}")),
            )
            .child(h_flex().gap(px(1.)).children((0..5).map(|i| {
                let colour = if i < green {
                    green_tone
                } else if i < green + red {
                    red_tone
                } else {
                    empty
                };
                div().size(px(7.)).rounded(px(1.)).bg(colour)
            }))),
    )
}

/// Over a file whose end is missing.
fn cut(cx: &App) -> AnyElement {
    div()
        .id("code-cut")
        .test_support()
        .text_sm()
        .text_color(Tone::Failed.hsla(cx))
        .child(t!(
            "这个文件的改动太长，只显示前面一部分，后面的没有显示",
            "This file's changes are too long: only the first part is shown"
        ))
        .into_any_element()
}

/// Over a file that may read differently from what runs.
fn warning(item: Option<&Item>, cx: &App) -> AnyElement {
    let line = item
        .and_then(|i| i.text.as_deref())
        .and_then(flipped::in_patch)
        .unwrap_or_default();
    div()
        .id("code-flipped")
        .test_support()
        .text_sm()
        .text_color(Tone::Failed.hsla(cx))
        .child(tf!(
            "第 {} 行有看不见的字符，会打乱显示的顺序：看到的可能和真正运行的不一样",
            "Line {} has hidden characters that change the order text is shown in: what you see may not be what runs",
            line
        ))
        .into_any_element()
}

impl Render for Stack {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.place_notes(cx);
        let this = cx.entity().downgrade();
        let find =
            |items: &std::rc::Rc<Vec<Item>>, k: &str| items.iter().find(|i| i.key() == k).cloned();
        let (bars, bar_of) = (self.items.clone(), this.clone());
        let open = self.open.clone();
        let (empty, room_of) = (self.items.clone(), this.clone());
        let (cards, notes) = (self.items.clone(), self.notes.clone());
        let (lines, box_in) = (self.items.clone(), self.notes.clone());
        let diff = Diff::new(&self.state)
            .line_number(true)
            .sticky_header(true)
            .soft_wrap(true)
            // The files come whole: an `@@` line would only repeat the line numbers.
            .hunk_separator(DiffHunkSeparator::LineInfo)
            .render_header(move |f, _, cx| match find(&bars, f.path()) {
                Some(item) => Self::bar(&bar_of, &item, open.contains(f.path().as_str()), cx),
                None => div().into_any_element(),
            })
            .notice(move |f, _, cx| {
                let item = find(&empty, f.path())?;
                let page = room_of.upgrade()?;
                Some(page.update(cx, |page, cx| page.instead(&item, &room_of, cx)))
            })
            .annotations(self.marks.1.iter().cloned())
            .render_annotation(move |a, _, cx| {
                let (id, placed) = (a.id().to_string(), a.position().is_some());
                if id.starts_with(CUT) {
                    return cut(cx);
                }
                if id.starts_with(WARNING) {
                    return warning(find(&cards, a.path()).as_ref(), cx);
                }
                notes.update(cx, |n, cx| n.card(&id, placed, cx))
            })
            .on_add_annotation(move |range, window, cx| {
                let Some(item) = find(&lines, range.path()) else {
                    return;
                };
                let range = stack::plain_range(range, &item.file.path);
                let text = item.text.unwrap_or_default();
                box_in.update(cx, |n, cx| n.comment_on(&range, &text, window, cx));
            });
        div()
            .id("code-diff")
            .test_support()
            .aria_label("diff")
            .size_full()
            .h(relative(1.))
            .child(diff)
    }
}

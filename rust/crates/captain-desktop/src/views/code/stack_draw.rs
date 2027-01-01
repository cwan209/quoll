//! How the page of all files looks: each file's bar, what stands in for lines that cannot be
//! shown, and the comments. Part of [`super::Stack`].

use std::path::Path;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::diff::{Diff, DiffHunkSeparator};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, MouseButton, TestSupportExt as _, WeakEntity, Window, div, px,
    relative,
};

use super::super::boilerplate::Roll;
use super::super::fold::folds;
use super::super::inner::named;
use super::super::model::{FileStatus, binary};
use super::super::sections::{Head, Pr};
use super::super::stack::{Item, squares};
use super::super::ticks::Tick;
use super::super::{flipped, stack};
use super::{Asks, CUT, OF, Stack, WARNING};
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::reader::file::is_markdown;
use crate::views::task::files::is_picture;
use crate::views::task::prs_view::picture;
use crate::{t, tf};

/// A picture's place on the page; its own view scrolls and enlarges it.
const PICTURE: f32 = 420.;

impl Stack {
    /// The bar over a file: its name, how much of it changed, and what can be done with it.
    fn bar(this: &WeakEntity<Self>, item: &Item, open: bool, tick: Tick, cx: &App) -> AnyElement {
        if let Some(head) = &item.head {
            return title(&item.task, head, cx);
        }
        if let Some(roll) = &item.roll {
            return boilerplate(&item.task, roll, cx);
        }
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
                            .overflow_hidden()
                            .whitespace_nowrap()
                            // The file's own name is at the end, and is what tells it apart.
                            .text_ellipsis_start()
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
                    }))
                    .when(tick == Tick::Stale, |d| {
                        let since = t!("你看过之后又改了", "Changed since you read it");
                        d.child(
                            div()
                                .id(id("code-stale"))
                                .test_support()
                                .flex_none()
                                .text_xs()
                                .text_color(Tone::Caution.hsla(cx))
                                .child(since),
                        )
                    }),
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
            .child(seen_box(this, id("code-seen"), k.clone(), tick))
            .into_any_element()
    }

    /// In the place of a file's lines when it has none to show.
    fn instead(&self, item: &Item, this: &WeakEntity<Self>, cx: &mut App) -> AnyElement {
        if !item.is_file() {
            return div().into_any_element();
        }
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
        // It is here, and has no lines the diff can draw.
        if item.text.is_some() {
            return words(
                t!(
                    "这个文件的改动在这里显示不了，请在编辑器里看",
                    "This file's changes cannot be shown here: see them in the editor"
                ),
                cx,
            );
        }
        let asked = self.asked.contains(&k);
        let (this, task, path) = (this.clone(), item.task.clone(), item.file.path.clone());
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
                            cx.emit(Asks::Text(task.clone(), path.clone()));
                            cx.notify();
                        });
                    })
            }))
            .into_any_element()
    }
}

/// Over a subtask's files: its name, its PR and what it did.
fn title(task: &str, head: &Head, cx: &App) -> AnyElement {
    let muted = Tone::Muted.hsla(cx);
    h_flex()
        .id(gpui_kit::SharedString::from(format!("code-section-{task}")))
        .test_support()
        .aria_label(head.title.clone())
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .flex_none()
                .max_w(relative(0.6))
                .truncate()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(head.title.clone()),
        )
        .children(head.pr.as_ref().map(|pr| pr_link(task, pr, cx)))
        .children(head.said.clone().map(|said| {
            div()
                .id(gpui_kit::SharedString::from(format!("code-said-{task}")))
                .test_support()
                .aria_label(said.clone())
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(muted)
                .child(said)
        }))
        .into_any_element()
}

/// The line that stands for a section's boilerplate. The arrow beside it opens it.
fn boilerplate(task: &str, roll: &Roll, cx: &App) -> AnyElement {
    let said = roll.said();
    div()
        .id(gpui_kit::SharedString::from(format!("code-roll-{task}")))
        .test_support()
        .aria_label(said.clone())
        .w_full()
        .min_w_0()
        .truncate()
        .text_sm()
        .text_color(Tone::Muted.hsla(cx))
        .child(said)
        .into_any_element()
}

/// The PR of a section: a press opens it on GitHub.
fn pr_link(task: &str, pr: &Pr, cx: &App) -> AnyElement {
    let (url, hover) = (pr.url.clone(), Tone::Selected.hsla(cx));
    h_flex()
        .id(gpui_kit::SharedString::from(format!("code-pr-{task}")))
        .test_support()
        .aria_label(pr.number.clone())
        .flex_none()
        .px_1()
        .gap_1()
        .rounded_sm()
        .cursor_pointer()
        .text_sm()
        .text_color(Tone::Muted.hsla(cx))
        .hover(|d| d.bg(hover))
        .child(picture(pr.shape, pr.colour, cx).size_3p5())
        .child(pr.number.clone())
        .on_click(move |_, _, cx| {
            // The bar under it folds the section.
            cx.stop_propagation();
            cx.open_url(&url);
        })
        .into_any_element()
}

fn seen_box(
    this: &WeakEntity<Stack>,
    id: gpui_kit::SharedString,
    key: String,
    tick: Tick,
) -> AnyElement {
    let this = this.clone();
    div()
        .flex_none()
        // The bar under it folds the file.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Checkbox::new(id)
                .small()
                .label(t!("看过", "Seen"))
                .checked(tick == Tick::Seen)
                .on_click(move |on: &bool, _, cx| {
                    let on = *on;
                    let _ = this.update(cx, |this, cx| this.tick(&key, on, cx));
                }),
        )
        .into_any_element()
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
        for (notes, _) in self.others.values() {
            // The cards say so again as they are laid out.
            notes.read(cx).header_cards.borrow_mut().clear();
        }
        let this = cx.entity().downgrade();
        let find =
            |items: &std::rc::Rc<Vec<Item>>, k: &str| items.iter().find(|i| i.key() == k).cloned();
        let (bars, bar_of) = (self.items.clone(), this.clone());
        let (open, ticks) = (self.open.clone(), self.ticks.clone());
        let (empty, room_of) = (self.items.clone(), this.clone());
        let (cards, cards_of) = (self.items.clone(), this.clone());
        let (lines, lines_of) = (self.items.clone(), this.clone());
        let diff = Diff::new(&self.state)
            .line_number(true)
            .sticky_header(true)
            .soft_wrap(true)
            // The files come whole: an `@@` line would only repeat the line numbers.
            .hunk_separator(DiffHunkSeparator::LineInfo)
            .render_header(move |f, _, cx| match find(&bars, f.path()) {
                Some(item) => {
                    let k = f.path().as_str();
                    let tick = ticks.get(k).copied().unwrap_or(Tick::No);
                    Self::bar(&bar_of, &item, open.contains(k), tick, cx)
                }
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
                let (task, id) = id.split_once(OF).unwrap_or_default();
                let notes = cards_of.read_with(cx, |page, _| page.notes_of(task).clone());
                notes.map_or_else(
                    |_| div().into_any_element(),
                    |n| n.update(cx, |n, cx| n.card(id, placed, cx)),
                )
            })
            .on_add_annotation(move |range, window, cx| {
                let Some(item) = find(&lines, range.path()) else {
                    return;
                };
                let range = stack::plain_range(range, &item.file.path);
                let text = item.text.unwrap_or_default();
                let _ = lines_of.update(cx, |page, cx| {
                    let here = page.notes_of(&item.task).clone();
                    // One box at a time: the words in another are kept as a comment not sent.
                    for n in page.all_notes().filter(|n| **n != here) {
                        n.update(cx, |n, cx| {
                            n.put_away(cx);
                        });
                    }
                    here.update(cx, |n, cx| n.comment_on(&range, &text, window, cx));
                });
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

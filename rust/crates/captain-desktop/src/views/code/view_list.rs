//! The code tab's list: the changed files under their folders, the subtasks not merged yet, and
//! the files whose comments outlived them. Part of [`super::CodeView`]; split off to keep `view.rs`
//! small.

use std::collections::HashMap;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, FontWeight, SharedString, Stateful, TestSupportExt as _, div, px,
};

use super::super::changed::{Line, lines};
use super::super::list_edge::{Over, sized};
use super::super::model::Row;
use super::super::note::diff_note;
use super::super::review::{counts, gone};
use super::super::sections::Head;
use super::super::stack::key;
use super::sections::Listed;
use super::{CodeView, Shown};
use crate::app::nav;
use crate::app::routes::{Route, TaskTab};
use crate::ui::tone::Tone;
use crate::views::task::repo;
use crate::{t, tf};

/// In the place of a file's letter once it is ticked as read.
const DONE: &str = "✓";

impl CodeView {
    /// The files with comments that are not done with, and how many each has.
    pub(super) fn commented(&self, cx: &App) -> HashMap<String, usize> {
        let notes = self.notes.read(cx);
        counts(notes.threads(), notes.drafts(cx))
    }

    /// The line above the file list: the load error, the no-repo note, or the diff's own note.
    fn list_note(&self, plain: bool) -> Option<String> {
        match self.state.error(&self.task_id) {
            Some(e) => Some(e.to_owned()),
            None if plain => Some(no_repo_note()),
            None => self.state.diff(&self.task_id).and_then(diff_note),
        }
    }

    pub(super) fn list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let plain = self.state.is_plain(&self.task_id);
        let notes = self.notes.read(cx);
        let (threads, drafts) = (notes.threads(), notes.drafts(cx));
        let counts = self.commented(cx);
        let all = self.rows();
        let listed: Vec<&str> = all
            .iter()
            .filter_map(|r| match r {
                Row::File { path, .. } => Some(path.as_str()),
                Row::Pending { .. } => None,
            })
            .collect();
        let lost = if plain || self.state.diff(&self.task_id).is_none() {
            Vec::new()
        } else {
            gone(threads, drafts, &listed)
        };
        let lost: Vec<AnyElement> = lost
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let n = counts.get(&path).copied().unwrap_or(0);
                self.gone_row(i, path, n, cx).into_any_element()
            })
            .collect();
        let (mut dirs, mut files) = (0, 0);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut marked = None;
        for part in self.listed(cx) {
            if let Some(head) = &part.head {
                rows.push(self.part_row(&part, head, cx));
                if self.shut.contains(&key(&part.task, "")) {
                    continue;
                }
            }
            let open = |dir: &str| !self.shut.contains(&key(&part.task, dir));
            let mut rolled_row = self.roll_row(&part, cx);
            let more = (self.all.stack.read(cx).unrolled(&part.task)).then(|| part.rolled.clone());
            let own = lines(part.rows.clone(), &open).into_iter().map(Some);
            let more = lines(more.unwrap_or_default(), &open).into_iter().map(Some);
            for line in own.chain([None]).chain(more) {
                let Some(line) = line else {
                    rows.extend(rolled_row.take());
                    continue;
                };
                let n = if matches!(line, Line::Dir { .. }) {
                    &mut dirs
                } else {
                    &mut files
                };
                *n += 1;
                if matches!(&line, Line::File { path, .. } if self.marked(&part.task, path)) {
                    marked = Some((rows.len(), part.task.clone()));
                }
                rows.push(self.line(*n - 1, line, plain, &part, cx));
            }
        }
        let note = self.list_note(plain);
        // Only when another row is marked: the person may scroll the list away from it.
        let row = marked.zip(self.selected.clone());
        let row = row.map(|((i, task), path)| (i, (task, path)));
        if let Some((i, row)) = row.filter(|(_, row)| self.list_row.as_ref() != Some(row)) {
            self.list_at.scroll_to_item(i + usize::from(note.is_some()));
            self.list_row = Some(row);
        }
        let column = v_flex().id("code-files").test_support();
        sized(column, self.stacked, Over::Most(0.3), cx.entity_id(), cx)
            .overflow_y_scroll()
            .track_scroll(&self.list_at)
            .children(note.map(|n| {
                div()
                    .p_2()
                    .text_xs()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(n)
            }))
            .children(rows)
            .children(lost)
    }

    fn marked(&self, task: &str, path: &str) -> bool {
        self.selected.as_deref() == Some(path) && self.within.as_ref().is_none_or(|t| t == task)
    }

    /// One line of the tree. `i` counts folders apart from the rest.
    fn line(
        &self,
        i: usize,
        line: Line,
        plain: bool,
        part: &Listed,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let counts = &part.comments;
        let comments = |n: usize| tf!("{n} 条评论", "comments: {n}");
        match line {
            Line::Dir {
                depth,
                name,
                path,
                open,
                files,
            } => {
                // What a shut folder hides is still counted.
                let inside = format!("{path}/");
                let hidden = counts.iter().filter(|(p, _)| p.starts_with(&inside));
                let hidden: usize = hidden.map(|(_, n)| n).sum();
                let mut meta = Vec::new();
                if !open {
                    meta.push(crate::ui::language::files(files as u64));
                    meta.extend((hidden > 0).then(|| comments(hidden)));
                }
                let arrow = if open { "▾" } else { "▸" };
                let shut = key(&part.task, &path);
                Self::row(("code-dir", i), depth, arrow, &name, &meta.join(" · "), cx)
                    .test_support()
                    .aria_label(path.clone())
                    .aria_expanded(open)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.turn(&shut, cx);
                    }))
                    .into_any_element()
            }
            Line::File {
                depth,
                name,
                path,
                label,
                old,
                status,
                counts: changed,
                overlap,
            } => {
                let letter = status.letter().to_string();
                let seen = part.seen.contains(&path);
                let mark = match letter.as_str() {
                    _ if plain => "",
                    _ if seen => DONE,
                    letter => letter,
                };
                let mut notes = Vec::new();
                notes.extend(old.map(|old| tf!("原来是 {old}", "was {old}")));
                notes.extend(
                    overlap.then(|| {
                        t!("不止一个子任务改了", "changed by several subtasks").to_owned()
                    }),
                );
                notes.extend(counts.get(&path).map(|n| comments(*n)));
                let label = if plain {
                    label
                } else {
                    format!("{letter} {label}")
                };
                let label = if seen {
                    tf!("{label}，看过", "{label}, seen")
                } else {
                    label
                };
                let task = part.task.clone();
                let selected = self.marked(&task, &path);
                Self::row(("code-row", i), depth, mark, &name, &changed, cx)
                    .test_support()
                    // The whole path: read out alone, a name does not say which file it is.
                    .aria_label(label)
                    .when(seen, |d| d.opacity(0.6))
                    .aria_selected(selected)
                    .when(selected, |d| d.bg(Tone::Selected.hsla(cx)))
                    .when(!notes.is_empty(), |d| {
                        d.child(
                            div()
                                .pl(px(18.))
                                .text_xs()
                                .text_color(Tone::Muted.hsla(cx))
                                .child(notes.join(" · ")),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The daemon answers one connection in order: the file first, then the
                        // list asked again (#684), or the diff waits for a whole re-list.
                        this.within = Some(task.clone());
                        this.open_file(path.clone(), cx);
                        this.relist(false, cx);
                    }))
                    .into_any_element()
            }
            Line::Pending {
                task_id,
                title,
                files,
            } => self.pending(i, task_id, &title, files, cx),
        }
    }

    /// Shuts or opens a folder or a section of the list.
    fn turn(&mut self, which: &str, cx: &mut Context<Self>) {
        if !self.shut.remove(which) {
            self.shut.insert(which.to_owned());
        }
        cx.notify();
    }

    /// The title over a subtask's files, with its PR's number at the right.
    fn part_row(&self, part: &Listed, head: &Head, cx: &Context<Self>) -> AnyElement {
        let which = key(&part.task, "");
        let open = !self.shut.contains(&which);
        let muted = Tone::Muted.hsla(cx);
        h_flex()
            .id(SharedString::from(format!("code-part-{}", part.task)))
            .test_support()
            .aria_label(head.title.clone())
            .aria_expanded(open)
            .pl_3()
            .pr_3()
            .pt_2()
            .pb_1()
            .gap_1()
            .cursor_pointer()
            .hover(|d| d.bg(Tone::Selected.hsla(cx)))
            .child(div().text_color(muted).child(if open { "▾" } else { "▸" }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(head.title.clone()),
            )
            .children(head.pr.as_ref().map(|pr| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted)
                    .child(pr.number.clone())
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(&which, cx)))
            .into_any_element()
    }

    /// In the place of a section's boilerplate: how much of it there is.
    fn roll_row(&self, part: &Listed, cx: &Context<Self>) -> Option<AnyElement> {
        if part.roll.is_empty() {
            return None;
        }
        let open = self.all.stack.read(cx).unrolled(&part.task);
        let lines = part.roll.lines();
        let said = tf!("样板 {lines} 行", "Boilerplate: lines {lines}");
        let task = part.task.clone();
        Some(
            h_flex()
                .id(SharedString::from(format!("code-rolled-{task}")))
                .test_support()
                .aria_label(said.clone())
                .aria_expanded(open)
                .px_3()
                .gap_1()
                .cursor_pointer()
                .text_sm()
                .text_color(Tone::Muted.hsla(cx))
                .hover(|d| d.bg(Tone::Selected.hsla(cx)))
                .child(div().min_w(px(14.)).child(if open { "▾" } else { "▸" }))
                .child(said)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let stack = this.all.stack.clone();
                    stack.update(cx, |s, cx| s.go_to_roll(&task, !open, cx));
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// A subtask that is not merged yet: a click goes to its own changes.
    fn pending(
        &self,
        i: usize,
        id: String,
        title: &str,
        files: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = crate::ui::language::files(files as u64);
        let mut label = format!("⏳ {title}");
        let mut meta = tf!("还没合并 · {files}", "Not merged yet · {files}");
        // One in another repository never comes to this branch: it goes out from there.
        let data = nav::store(cx).read(cx).data();
        if let Some(place) = repo::elsewhere(data, &id, &self.task_id) {
            label = format!("{label} · {place}");
            meta = format!("{place} · {meta}");
        }
        Self::row(("code-row", i), 0, "⏳", title, &meta, cx)
            .test_support()
            .aria_label(label)
            .on_click(cx.listener(move |_, _, _, cx| {
                let (id, tab) = (id.clone(), TaskTab::Code);
                nav::go(Route::Task { id, tab }, cx);
            }))
            .into_any_element()
    }

    /// The parts every line has: its mark or arrow, its name, and the grey words at the right.
    fn row(
        id: (&'static str, usize),
        depth: usize,
        mark: &str,
        name: &str,
        meta: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tone = if mark == DONE {
            Tone::Success
        } else {
            Tone::Muted
        };
        let depth = u8::try_from(depth).unwrap_or(u8::MAX);
        // A name may hold a line break, and a row is one line.
        let name = name.replace(char::is_control, " ");
        div()
            .id(id)
            .pl(px(12. + 12. * f32::from(depth)))
            .pr_3()
            .cursor_pointer()
            .hover(|d| d.bg(Tone::Selected.hsla(cx)))
            .child(
                h_flex()
                    .gap_1()
                    .font_family(crate::ui::mono(cx))
                    .child(
                        div()
                            .min_w(px(14.))
                            .flex_none()
                            .text_color(tone.hsla(cx))
                            .child(mark.to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(Tone::Text.hsla(cx))
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(Tone::Muted.hsla(cx))
                            .child(meta.to_owned()),
                    ),
            )
    }

    /// A file whose comments outlived it in the diff.
    fn gone_row(
        &self,
        i: usize,
        path: String,
        n: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.selected.as_deref() == Some(path.as_str());
        let label: SharedString = path.clone().into();
        div()
            .id(("code-gone", i))
            .test_support()
            .aria_label(label.clone())
            .px_3()
            .py_1()
            .cursor_pointer()
            .when(selected, |d| d.bg(Tone::Selected.hsla(cx)))
            .hover(|d| d.bg(Tone::Selected.hsla(cx)))
            .child(
                div()
                    .font_family(crate::ui::mono(cx))
                    .text_color(Tone::Muted.hsla(cx))
                    .child(label),
            )
            .child(div().text_xs().text_color(Tone::Muted.hsla(cx)).child(tf!(
                "已经不在 diff 里 · {n} 条评论",
                "No longer in the diff · comments: {n}"
            )))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(&path, cx);
                this.shown = Shown::Gone(path.clone());
                cx.notify();
            }))
    }
}

fn no_repo_note() -> String {
    t!(
        "这个任务不用仓库，没有 diff：下面是它目录里的文件",
        "This task has no repo and no diff: below are the files in its folder"
    )
    .to_owned()
}

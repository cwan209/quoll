//! 看过 on the page: ticking a file folds it to its bar, and one that changed since opens again.
//! Part of [`super::Stack`].

use gpui_kit::App;
use gpui_kit::component::diff::{DiffSide, DiffState};
use gpui_kit::prelude::*;

use super::super::fold::first_shown;
use super::super::stack::Item;
use super::super::ticks::{Tick, Ticks};
use super::Stack;

impl Stack {
    fn tick_of(&self, item: &Item, cx: &App) -> Tick {
        cx.try_global::<Ticks>().map_or(Tick::No, |t| {
            t.of(&self.task, &item.task, &item.file.path, &item.mark())
        })
    }

    /// Whether the file is ticked as it is now.
    #[must_use]
    pub fn seen(&self, key: &str) -> bool {
        self.ticks.get(key) == Some(&Tick::Seen)
    }

    /// How many of the files are ticked, and how many there are, folded sections and all. What
    /// stands behind a line of boilerplate is not counted: the bar would never get to its end.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        let files = self.given.iter().filter(|i| i.is_file() && !i.rolled);
        files.fold((0, 0), |(seen, all), i| {
            (seen + usize::from(self.seen(&i.key())), all + 1)
        })
    }

    /// Reads the ticks for the files as they are now. A file is folded or opened only when its tick
    /// came or went: one the person opened again to look something up stays open.
    pub(super) fn fold_seen(&mut self, cx: &mut Context<Self>) {
        let now: Vec<(String, Tick)> = (self.given.iter())
            .filter(|i| i.is_file())
            .map(|i| (i.key(), self.tick_of(i, cx)))
            .collect();
        let turned = |to: bool| {
            let was = |k: &String| self.seen(k);
            let turned = now
                .iter()
                .filter(|(k, t)| (*t == Tick::Seen) == to && was(k) != to);
            turned.map(|(k, _)| k.clone().into()).collect::<Vec<_>>()
        };
        let (shut, open) = (turned(true), turned(false));
        self.ticks = now.into_iter().collect();
        self.state.update(cx, |s, cx| {
            s.set_files_collapsed(shut, true, cx);
            s.set_files_collapsed(open, false, cx);
        });
    }

    /// The box in a file's bar.
    pub(super) fn tick(&mut self, k: &str, on: bool, cx: &mut Context<Self>) {
        let Some(item) = self.item(k).cloned() else {
            return;
        };
        let (page, task, path) = (self.task.clone(), &item.task, &item.file.path);
        cx.default_global::<Ticks>()
            .set(&page, task, path, &item.mark(), on);
        // Read further down than its start, its bar is held at the top: the next file has to be in
        // sight after it, not the middle of whatever comes later.
        let start = item.text.as_deref().map_or(0, first_shown) as usize;
        let top = self.state.read(cx).top_visible_line(DiffSide::Modified);
        let inside = top.is_some_and(|t| t.path().as_str() == k && t.line() > start);
        self.fold_seen(cx);
        if on && inside {
            self.state.update(cx, |s, cx| s.scroll_to_file(k, cx));
        }
        cx.notify();
    }

    // ---- every file at once ----

    /// Whether no file has folded lines the person could open.
    #[must_use]
    pub fn all_open(&self) -> bool {
        let folds = |i: &&Item| i.text.as_deref().is_some_and(super::super::fold::folds);
        self.files()
            .filter(folds)
            .all(|i| self.open.contains(&i.key()))
    }

    pub fn unfold_all(&mut self, on: bool, cx: &mut Context<Self>) {
        self.open = if on {
            self.files().map(Item::key).collect()
        } else {
            std::collections::HashSet::new()
        };
        self.keeping_top(cx, |this, cx| {
            if on {
                this.state.update(cx, DiffState::expand_unchanged);
            } else {
                this.state.update(cx, DiffState::collapse_unchanged);
                this.seen.clear();
                this.show_commented(cx);
            }
        });
        cx.notify();
    }
}

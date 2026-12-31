//! The page of all changed files inside the code tab: what goes on it, and when one file is shown
//! alone instead. Part of [`super::CodeView`].

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use captain_protocol::{CaptainError, ErrorCode};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity};
use serde_json::Value;

use super::super::changed::{Line, lines};
use super::super::inner::named;
use super::super::model::{DiffResult, diff_call, page_call, parse};
use super::super::patches::{Patch, Sig};
use super::super::stack::Item;
use super::super::stack_view::{Asks, Stack};
use super::{CodeView, Shown};
use crate::views::reader::file::is_markdown;

pub(super) struct All {
    pub stack: Entity<Stack>,
    /// Long files the person asked for, as the list had them then.
    long: HashMap<String, (Option<Sig>, Patch)>,
}

impl All {
    pub fn new(stack: Entity<Stack>) -> Self {
        Self {
            stack,
            long: HashMap::new(),
        }
    }

    pub fn leave(&mut self, task: &str, cx: &mut App) {
        self.long.clear();
        self.stack.update(cx, |s, cx| s.set_task(task, cx));
    }
}

fn d_has(d: Option<&DiffResult>, path: &str) -> bool {
    d.is_some_and(|d| d.files.iter().any(|f| f.path == path))
}

impl CodeView {
    /// The node's files with their patches. A daemon from before protocol 1.114 refuses the word:
    /// its files come without, and each can be asked for on the page.
    pub(super) fn ask_page(
        task: &str,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<Value, CaptainError>, &mut Context<Self>) + 'static,
    ) {
        let usual = diff_call(task, None);
        Self::send(&page_call(task), cx, move |this, reply, cx| {
            if matches!(&reply, Err(e) if e.code() == ErrorCode::Validation) {
                Self::send(&usual, cx, done);
            } else {
                done(this, reply, cx);
            }
        });
    }

    /// Puts the listed files on the page, in the list's order.
    pub(super) fn feed(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.state.diff(&self.task_id).filter(|_| !self.is_plain()) else {
            return;
        };
        let texts: HashMap<&str, &Arc<str>> = d
            .patches
            .iter()
            .flatten()
            .map(|p| (p.path.as_str(), &p.patch))
            .collect();
        let order = lines(self.listed_rows(cx), &|_| true);
        let items: Vec<Item> = order
            .into_iter()
            .filter_map(|l| match l {
                Line::File { path, .. } => d.files.iter().find(|f| f.path == path),
                _ => None,
            })
            .map(|f| {
                let long = self.all.long.get(&f.path);
                let long = long.filter(|(sig, _)| *sig == Some(Sig::of(d, f)));
                let text = texts.get(f.path.as_str()).map(|t| (*t).clone());
                Item {
                    task: self.task_id.clone(),
                    file: f.clone(),
                    cut: text.is_none() && long.is_some_and(|(_, p)| p.cut),
                    text: text.or_else(|| long.map(|(_, p)| p.text.clone())),
                }
            })
            .collect();
        let empty = items.is_empty();
        self.all.stack.update(cx, |s, cx| s.set(items, cx));
        // The open file left the changes: its comments, the one being written too, stay in sight.
        let left = self.selected.clone().filter(|path| {
            matches!(self.shown, Shown::All)
                && !d_has(self.state.diff(&self.task_id), path)
                && !self
                    .notes
                    .update(cx, |n, cx| n.cards_of(path, cx))
                    .is_empty()
        });
        if let Some(path) = left {
            self.shown = Shown::Gone(path);
        }
        if matches!(self.shown, Shown::All | Shown::Nothing) {
            let on_page = |s: &Stack| {
                let is = |path: &String| s.items().iter().any(|i| i.file.path == *path);
                self.selected.as_ref().is_some_and(is)
            };
            let stack = self.all.stack.read(cx);
            if !on_page(stack) {
                self.selected = stack.here(cx);
            }
        }
        match self.shown {
            Shown::All if empty => self.shown = Shown::Nothing,
            Shown::Nothing if !empty => self.shown = Shown::All,
            _ => {}
        }
        cx.notify();
    }

    /// Whether a click on this file goes to its place on the page.
    pub(super) fn on_the_page(&self, path: &str) -> bool {
        !self.is_plain() && !self.wants_alone(path)
    }

    /// A patch is read as the diff it holds, and Markdown as a document once that was chosen.
    fn wants_alone(&self, path: &str) -> bool {
        named(path) && self.pages.patches || is_markdown(Path::new(path)) && self.pages.diffs
    }

    pub(super) fn go(&mut self, path: &str, cx: &mut Context<Self>) {
        self.selected = Some(path.to_owned());
        self.shown = Shown::All;
        self.all.stack.update(cx, |s, cx| s.go(path, cx));
        cx.notify();
    }

    pub(super) fn asked(&mut self, ask: &Asks, cx: &mut Context<Self>) {
        match ask {
            Asks::At(path) => {
                if self.selected.as_ref() != Some(path) {
                    self.selected = Some(path.clone());
                    cx.notify();
                }
            }
            Asks::Alone(path) => {
                self.pages.diffs = is_markdown(Path::new(path));
                self.pages.patches |= named(path);
                self.open_alone(path.clone(), cx);
            }
            Asks::Text(path) => self.ask_long(path.clone(), cx),
        }
    }

    fn ask_long(&mut self, path: String, cx: &mut Context<Self>) {
        let task = self.task_id.clone();
        let sig = self.sig(&path);
        Self::ask_patch(&task.clone(), &path.clone(), cx, move |this, reply, cx| {
            let got = reply
                .and_then(|v| parse::<DiffResult>("code.diff", v))
                .ok()
                .and_then(Patch::of);
            if this.task_id != task {
                return;
            }
            if let Some(p) = got {
                this.all.long.insert(path.clone(), (sig, p));
            }
            this.all.stack.update(cx, |s, cx| s.answered(&path, cx));
            this.feed(cx);
        });
    }

    /// From one file back to all of them, at that file.
    pub(super) fn show_all(&mut self, cx: &mut Context<Self>) {
        self.feed(cx);
        self.shown = Shown::All;
        if let Some(path) = self.selected.clone() {
            self.go(&path, cx);
        }
        cx.notify();
    }
}

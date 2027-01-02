//! Quoll's list of PRs in the chat: what is new, and the rest on a click ([`list_fold`]).

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context};

use super::super::attach;
use super::super::chat::Line;
use super::super::list_fold::{self, Fold};
use super::CaptainPanel;
use super::history::shown_text;
use crate::tf;
use crate::ui::parts;
use crate::ui::tone::Tone;

/// The list and whether the person opened it. The next one starts folded again.
#[derive(Debug, Default)]
pub(super) struct PrList {
    message: String,
    fold: Option<Fold>,
    open: bool,
}

impl PrList {
    pub(super) fn message(&self) -> &str {
        &self.message
    }

    /// What to show in place of `line`'s own words.
    pub(super) fn of(&self, line: &Line) -> Option<&str> {
        let fold = self.fold.as_ref().filter(|_| !self.open)?;
        (line.id == self.message).then_some(fold.shown.as_str())
    }
}

/// The line under the list that opens the rest of it and folds it again.
#[allow(missing_debug_implementations)] // holds a closure
pub struct Rest {
    pub message: String,
    hidden: usize,
    open: bool,
    toggle: Arc<dyn Fn(&mut App)>,
}

/// The quiet line that opens what is folded.
pub(super) fn unfold(id: &'static str, label: String, cx: &App) -> Button {
    let button = parts::quiet(id, label).text().small();
    button.text_color(Tone::Muted.hsla(cx))
}

impl Rest {
    pub fn button(&self, cx: &App) -> AnyElement {
        let label = if self.open {
            crate::t!("▾ 收起旧的", "▾ Hide the old ones").to_owned()
        } else {
            tf!("▸ 另外 {} 个还开着", "▸ {} more are open", self.hidden)
        };
        let toggle = Arc::clone(&self.toggle);
        h_flex()
            .mt_1()
            .pt_1()
            .border_t_1()
            .border_color(Tone::Muted.hsla(cx).opacity(0.25))
            .child(unfold("captain-list-rest", label, cx).on_click(move |_, _, cx| toggle(cx)))
            .into_any_element()
    }
}

impl CaptainPanel {
    /// Notes which message is the list now, and shows its news only.
    pub(super) fn fold_list(&mut self, message: Option<&str>, cx: &mut Context<Self>) {
        let message = message.unwrap_or_default();
        if self.pr_list.message == message {
            return;
        }
        let line = self.chat.iter().find(|(l, _)| l.id == message);
        // Not on a page read so far: looked for again with the next one.
        let Some((line, _)) = line else { return };
        self.pr_list = PrList {
            message: message.to_owned(),
            fold: list_fold::fold(&line.text),
            open: false,
        };
        self.show_list(cx);
    }

    /// Opens the list when what was looked for is in it: it may be in what is folded.
    pub(super) fn open_list_for(&mut self, message: &str, cx: &mut Context<Self>) {
        if self.pr_list.message == message && !self.pr_list.open {
            self.pr_list.open = true;
            self.show_list(cx);
        }
    }

    fn show_list(&self, cx: &mut Context<Self>) {
        let list = &self.pr_list;
        if list.fold.is_none() {
            return;
        }
        for (line, md) in self.chat.iter().filter(|(l, _)| l.id == list.message) {
            let text = list.of(line).unwrap_or(&line.text);
            let text = shown_text(&attach::pictures(text).0, &self.links.known);
            md.update(cx, |md, cx| md.set_text(&text, cx));
        }
        cx.notify();
    }

    pub(super) fn rest_of_list(&self, cx: &Context<Self>) -> Option<Rest> {
        let fold = self.pr_list.fold.as_ref()?;
        let me = cx.weak_entity();
        Some(Rest {
            message: self.pr_list.message.clone(),
            hidden: fold.hidden,
            open: self.pr_list.open,
            toggle: Arc::new(move |cx| {
                let _ = me.update(cx, |this, cx| {
                    this.pr_list.open = !this.pr_list.open;
                    this.show_list(cx);
                });
            }),
        })
    }
}

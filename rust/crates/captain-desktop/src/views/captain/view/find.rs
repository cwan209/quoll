//! ⌘F: the box over the chat, going to what it finds and marking the words there.

use gpui_kit::component::h_flex;
use gpui_kit::component::text::{RangeHighlight, TextViewState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, EntityId, SharedString, Subscription, TestSupportExt as _, Window,
    div,
};

use super::super::find::{Do, Find};
use super::super::list::Row;
use super::super::words;
use super::CaptainPanel;
use crate::app::shell;
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;

/// What ⌘F has on screen.
#[derive(Default)]
pub(super) struct Finding {
    pub(super) open: Option<(Entity<Find>, Subscription)>,
    /// The words marked in the messages, the one the person is at and the messages there were.
    marked: Option<(String, String, Vec<EntityId>)>,
    with_marks: Vec<Entity<TextViewState>>,
    /// The message whose words are still to be brought into view.
    reveal: Option<String>,
}

impl CaptainPanel {
    /// Opens the box, or goes back to it; with `words`, looks for those.
    pub(super) fn find(
        &mut self,
        words: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminal = false;
        let open = self.finding.open.as_ref().map(|(find, _)| find.clone());
        let find = open.unwrap_or_else(|| {
            let (store, days) = (self.store.clone(), self.days.clone());
            let find = cx.new(|cx| Find::new(store, days, window, cx));
            let does = cx.subscribe_in(&find, window, Self::find_does);
            self.finding.open = Some((find.clone(), does));
            find
        });
        if let Some(words) = words {
            find.update(cx, |f, cx| f.look_for(words, window, cx));
        }
        // Not yet: Home, being opened, or ⌘K, being closed, puts the keys elsewhere after this.
        window.defer(cx, move |window, cx| {
            find.update(cx, |f, cx| f.focus(window, cx));
        });
        cx.notify();
    }

    fn find_does(
        &mut self,
        _: &Entity<Find>,
        what: &Do,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match what {
            Do::Go(goal) => {
                self.open_list_for(goal.id(), cx);
                self.go_to(goal.clone(), cx);
                self.finding.reveal = Some(goal.id().to_owned());
            }
            // The chat stays where the person found something.
            Do::Close => {
                self.finding.open = None;
                self.focus(window, cx);
            }
            Do::Failed(text) => self.notice = Some((text.clone(), true)),
        }
        cx.notify();
    }

    /// Marks the words found in the messages, stronger in the one the person is at, and brings
    /// that one's first into view: a long message is taller than the window.
    pub(super) fn mark_words(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let found = self.finding.open.as_ref().and_then(|(f, _)| {
            let (words, at) = f.read(cx).found()?;
            Some((words.to_owned(), at.to_owned()))
        });
        let shown = rows.iter().map(|r| r.md.entity_id());
        let what = found.map(|(words, at)| (words, at, shown.collect::<Vec<_>>()));
        if self.finding.marked == what {
            return;
        }
        // Tried again as each finishes: that redraws the panel.
        if what.is_some() && rows.iter().any(|r| r.md.read(cx).is_parsing()) {
            return;
        }
        for md in std::mem::take(&mut self.finding.with_marks) {
            md.update(cx, TextViewState::clear_range_highlights);
        }
        if let Some((words, at, _)) = &what {
            let mark = Tone::Mark.hsla(cx);
            for row in rows {
                let here = row.line.id == *at;
                let ground = mark.opacity(if here { 0.7 } else { 0.3 });
                let reveal = here && self.finding.reveal.take_if(|id| id == at).is_some();
                let marked = row.md.update(cx, |md, cx| {
                    let places = words::places(md.rendered_text().as_str(), words);
                    let Some(first) = places.first().cloned() else {
                        return false;
                    };
                    let marks = places.into_iter().map(|r| RangeHighlight::new(r, ground));
                    let marked = md.set_range_highlights(marks, cx).is_ok();
                    if reveal {
                        let _ = md.reveal_range(first, cx);
                    }
                    marked
                });
                if marked {
                    self.finding.with_marks.push(row.md.clone());
                }
            }
        }
        self.finding.marked = what;
    }

    /// The line over the chat: model and cost, or the box in their place, whose words need the room.
    pub(super) fn find_or_spend(
        &self,
        line: String,
        detail: String,
        cx: &Context<Self>,
    ) -> AnyElement {
        if let Some((find, _)) = &self.finding.open {
            return find.clone().into_any_element();
        }
        let name = t!("在聊天里找", "Find in the chat");
        let button = parts::icon_for_keys("captain-find-open", Glyph::Search, name, cx)
            .on_click(cx.listener(|this, _, window, cx| this.find(None, window, cx)));
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .justify_end()
            .child(
                div()
                    .id("captain-spend")
                    .test_support()
                    .aria_label(SharedString::from(line.clone()))
                    .min_w_0()
                    .truncate()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(line)
                    .tooltip(parts::whole(detail)),
            )
            .child(parts::with_keys(
                "captain-find-keys",
                button,
                name,
                parts::key(shell::KEYS[6]),
            ))
            .into_any_element()
    }
}

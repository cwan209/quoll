//! Going to an old place in the chat and back to its newest message.

use captain_client::CallOptions;
use gpui_kit::{Context, Entity, Window};
use serde_json::json;

use super::super::bubbles::OnOldest;
use super::super::day_pick::{DayPick, Picked};
use super::super::pages::{self, Pages};
use super::super::visit::{Goal, Visit};
use super::CaptainPanel;
use crate::t;
use crate::views::failed;

/// Where in the chat the person is.
#[derive(Debug, Default)]
pub(super) struct Place {
    /// Old chat they went to, shown instead of the newest pages.
    pub(super) visit: Option<Visit>,
    /// The rows after those of the visit are on their way.
    newer_reading: bool,
    /// The place being read, to go to once it is there.
    going: Option<Goal>,
    /// The place to scroll to when the list is next laid out.
    pub(super) goal: Option<Goal>,
}

impl CaptainPanel {
    /// The pages on screen: those of the visit, or the newest.
    pub(super) fn shown_pages(&self) -> &Pages {
        self.place.visit.as_ref().map_or(&self.pages, Visit::pages)
    }

    pub(super) fn shown_pages_mut(&mut self) -> &mut Pages {
        match &mut self.place.visit {
            Some(visit) => visit.pages_mut(),
            None => &mut self.pages,
        }
    }

    pub(super) fn day_picked(
        &mut self,
        _: &Entity<DayPick>,
        picked: &Picked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match picked {
            Picked::Day(goal) => self.go_to(goal.clone(), cx),
            Picked::Failed(text) => self.notice = Some((text.clone(), true)),
        }
        self.focus(window, cx);
        cx.notify();
    }

    /// Shows the place `goal` in the chat.
    pub(super) fn go_to(&mut self, goal: Goal, cx: &mut Context<Self>) {
        self.place.going = None;
        if self.pages.has(goal.id()) {
            if self.place.visit.take().is_some() {
                self.show_pages(cx);
            }
            self.place.goal = Some(goal);
            return cx.notify();
        }
        if self.shown_pages().has(goal.id()) {
            self.place.goal = Some(goal);
            return cx.notify();
        }
        self.place.going = Some(goal.clone());
        let (id, limit, opts) = (goal.id(), pages::OLDER, CallOptions::default());
        let store = self.store.read(cx);
        // The rows before it, too: what a message shows can depend on what it answers.
        let before = json!({"cursor": id, "limit": limit});
        let before = store.call("captain.history", &before, &opts, cx);
        let since = json!({"id": id, "limit": limit});
        let since = store.call("captain.since", &since, &opts, cx);
        cx.spawn(async move |this, cx| {
            let (before, since) = (before.await, since.await);
            let _ = this.update(cx, |this, cx| {
                // Another place was asked for meanwhile.
                if this.place.going.as_ref() != Some(&goal) {
                    return;
                }
                this.place.going = None;
                match (before, since) {
                    (Ok(before), Ok(since)) => {
                        this.place.visit = Some(Visit::new(&before, &since));
                        this.place.goal = Some(goal);
                        this.show_pages(cx);
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let what = t!("翻到以前的聊天", "Go to the old messages");
                        this.notice = Some((failed(what, &e), true));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Back to the newest message, and on with it.
    pub(super) fn go_to_newest(&mut self, cx: &mut Context<Self>) {
        (self.place.going, self.place.goal) = (None, None);
        if self.place.visit.take().is_some() {
            self.show_pages(cx);
        }
        self.list.go_to_end(cx);
    }

    /// What to do once the person is at the last message of a visit.
    pub(super) fn on_newest(&self, cx: &Context<Self>) -> Option<OnOldest> {
        self.place.visit.as_ref()?.newer_at()?;
        if self.place.newer_reading {
            return None;
        }
        let me = cx.weak_entity();
        Some(Box::new(move |cx| {
            let me = me.clone();
            // The list is being laid out: not in the middle of it.
            cx.defer(move |cx| {
                let _ = me.update(cx, Self::read_newer);
            });
        }))
    }

    fn read_newer(&mut self, cx: &mut Context<Self>) {
        let at = self.place.visit.as_ref().and_then(|v| v.newer_at());
        let Some(at) = at.filter(|_| !self.place.newer_reading).map(str::to_owned) else {
            return;
        };
        self.place.newer_reading = true;
        let params = json!({"id": at, "limit": pages::OLDER});
        let store = self.store.read(cx);
        let task = store.call("captain.since", &params, &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            let reply = task.await;
            let _ = this.update(cx, |this, cx| {
                this.place.newer_reading = false;
                // Asked for again the next time the last messages are drawn.
                if let (Ok(page), Some(visit)) = (reply, &mut this.place.visit) {
                    visit.newer(&at, &page);
                    this.show_pages(cx);
                }
            });
        })
        .detach();
    }
}

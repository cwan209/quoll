//! ⌘F: the box over the chat, going to what it finds.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, SharedString, Subscription, TestSupportExt as _, Window, div,
};

use super::super::find::{Do, Find};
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
            Do::Go(goal) => self.go_to(goal.clone(), cx),
            // The chat stays where the person found something.
            Do::Close => {
                self.finding.open = None;
                self.focus(window, cx);
            }
            Do::Failed(text) => self.notice = Some((text.clone(), true)),
        }
        cx.notify();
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

//! ⌘F in the chat: the words to look for, how many messages of the whole chat hold them, and the
//! way from one to the next, the newest first.

use std::time::Duration;

use captain_client::CallOptions;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, EventEmitter, Focusable as _, KeyDownEvent, SharedString, Subscription,
    TestSupportExt as _, Window, div,
};
use serde_json::json;

use super::chat;
use super::day_pick::{self, DayPick};
use super::visit::Goal;
use super::words::holds;
use crate::store::Store;
use crate::t;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::failed;

/// How long after a key the words are looked for: not once for every letter of one.
const TYPED: Duration = Duration::from_millis(150);

/// What the chat is to do.
#[derive(Debug, Clone)]
pub enum Do {
    Go(Goal),
    Close,
    Failed(String),
}

#[allow(missing_debug_implementations)] // holds entities
pub struct Find {
    store: Entity<Store>,
    input: Entity<InputState>,
    days: Entity<DayPick>,
    /// What `hits` are for.
    words: String,
    /// The messages that hold them, the newest first.
    hits: Vec<String>,
    /// There are older ones than these.
    more: bool,
    at: usize,
    _typed: Subscription,
}

impl EventEmitter<Do> for Find {}

impl Find {
    pub fn new(
        store: Entity<Store>,
        days: Entity<DayPick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("在全部聊天里找", "Find in all of the chat"))
        });
        let typed = cx.subscribe(&input, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Change => this.typed(cx),
            InputEvent::PressEnter { shift: true, .. } => this.newer(cx),
            InputEvent::PressEnter { .. } => this.older(cx),
            _ => {}
        });
        Self {
            store,
            input,
            days,
            words: String::new(),
            hits: Vec::new(),
            more: false,
            at: 0,
            _typed: typed,
        }
    }

    /// The keys go to the box, what is in it chosen so that typing replaces it.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| {
            let all = 0..s.value().len();
            s.set_selections(vec![(all, false)], cx);
        });
        window.focus(&self.input.read(cx).focus_handle(cx), cx);
    }

    pub fn look_for(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |s, cx| s.set_value(words.to_owned(), window, cx));
        self.typed(cx);
    }

    /// The words found, and the message the person is at.
    #[must_use]
    pub fn found(&self) -> Option<(&str, &str)> {
        Some((&self.words, self.hits.get(self.at)?))
    }

    fn wanted(&self, cx: &Context<Self>) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let words = self.wanted(cx);
        if words == self.words {
            return;
        }
        if words.is_empty() {
            self.show(words, Vec::new(), false, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPED).await;
            let reply = this.update(cx, |this, cx| {
                (this.wanted(cx) == words).then(|| {
                    let params = json!({ "text": words });
                    let store = this.store.read(cx);
                    store.call("captain.find", &params, &CallOptions::default(), cx)
                })
            });
            let Ok(Some(reply)) = reply else { return };
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                // Typed on meanwhile.
                if this.wanted(cx) != words {
                    return;
                }
                match reply {
                    Ok(found) => {
                        let lines = chat::lines(&found).into_iter().rev();
                        let hits = lines.filter(|l| holds(&l.text, &words)).map(|l| l.id);
                        let hits = hits.collect();
                        this.show(words, hits, found["more"] == true, cx);
                    }
                    Err(e) => cx.emit(Do::Failed(failed(t!("搜聊天", "Search the chat"), &e))),
                }
            });
        })
        .detach();
    }

    fn show(&mut self, words: String, hits: Vec<String>, more: bool, cx: &mut Context<Self>) {
        (self.words, self.hits, self.more, self.at) = (words, hits, more, 0);
        self.go(cx);
    }

    fn go(&self, cx: &mut Context<Self>) {
        if let Some(id) = self.hits.get(self.at).cloned() {
            cx.emit(Do::Go(Goal::Message { id }));
        }
        cx.notify();
    }

    fn older(&mut self, cx: &mut Context<Self>) {
        if self.at + 1 < self.hits.len() {
            self.at += 1;
        }
        self.go(cx);
    }

    fn newer(&mut self, cx: &mut Context<Self>) {
        self.at = self.at.saturating_sub(1);
        self.go(cx);
    }

    /// `2/14`, the newest being 1.
    fn count(&self) -> String {
        if self.words.is_empty() {
            return String::new();
        }
        if self.hits.is_empty() {
            return t!("没找到", "Not found").to_owned();
        }
        let more = if self.more { "+" } else { "" };
        format!("{}/{}{more}", self.at + 1, self.hits.len())
    }

    fn key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "up" => self.older(cx),
            "down" => self.newer(cx),
            "escape" => cx.emit(Do::Close),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Find {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = SharedString::from(self.count());
        let (first, last) = (self.at == 0, self.at + 1 >= self.hits.len());
        h_flex()
            .id("captain-find")
            .test_support()
            .flex_1()
            .min_w_0()
            .gap_1()
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .id("captain-find-words")
                        .small()
                        .prefix(Glyph::Search.icon()),
                ),
            )
            .child(
                div()
                    .id("captain-find-count")
                    .test_support()
                    .aria_label(count.clone())
                    .flex_none()
                    .text_xs()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(count),
            )
            .child(
                parts::icon(
                    "captain-find-older",
                    Glyph::Up,
                    t!("更早的一条", "Older one"),
                    cx,
                )
                .disabled(last)
                .on_click(cx.listener(|this, _, _, cx| this.older(cx))),
            )
            .child(
                parts::icon(
                    "captain-find-newer",
                    Glyph::Down,
                    t!("更新的一条", "Newer one"),
                    cx,
                )
                .disabled(first)
                .on_click(cx.listener(|this, _, _, cx| this.newer(cx))),
            )
            .child(day_pick::button(&self.days, cx))
            .child(
                parts::icon(
                    "captain-find-close",
                    Glyph::Close,
                    t!("关掉搜索", "Close"),
                    cx,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Do::Close))),
            )
    }
}

//! One video beside the chat: it plays at once, and stops when the person looks at another page.

use std::path::{Path, PathBuf};
use std::time::Duration;

use captain_web::video::is_video;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Entity, MouseButton, SharedString, Subscription, TestSupportExt as _, Window, black, div,
};

use super::host::Host;
use crate::app::nav;
use crate::app::routes::Route;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::ui::typing::PAGE;
use crate::views::reader::file::{Stamp, stamp};
use crate::{t, tf};

enum Shown {
    /// Opened at the next draw, which has the window it needs.
    Closed,
    Open(Host),
    Failed(String),
}

#[allow(missing_debug_implementations)] // holds a view of the system's
pub struct VideoPage {
    file: PathBuf,
    /// The file as the player has it.
    stamp: Option<Stamp>,
    shown: Shown,
    _nav: Subscription,
}

impl VideoPage {
    pub fn new(file: PathBuf, cx: &mut App) -> Entity<Self> {
        let nav = nav::navigator(cx);
        cx.new(|cx| Self {
            stamp: stamp(&file),
            file,
            shown: Shown::Closed,
            _nav: cx.observe(&nav, |this: &mut Self, nav, cx| {
                // Out of sight it would go on talking.
                if let Shown::Open(host) = &this.shown
                    && *nav.read(cx).current() != Route::Home
                {
                    host.pause();
                }
            }),
        })
    }

    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The person clicked it once more: it plays on, or from the start when it was recorded again.
    pub fn again(&mut self, cx: &mut Context<Self>) {
        let now = stamp(&self.file);
        match &self.shown {
            Shown::Open(host) if now == self.stamp => host.play(),
            _ => {
                self.stamp = now;
                self.shown = Shown::Closed;
                cx.notify();
            }
        }
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = if is_video(&self.file) {
            Host::open(&self.file, window, cx)
        } else {
            Err(t!(
                "文件不在了，或者不是视频",
                "the file is gone or is no video"
            )
            .to_owned())
        };
        self.shown = match opened {
            Ok(host) => {
                host.play();
                cx.spawn(async move |this, cx| {
                    while this.update(cx, Self::unknown).unwrap_or(false) {
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                    }
                })
                .detach();
                Shown::Open(host)
            }
            Err(why) => Shown::Failed(why),
        };
    }

    /// Whether the player still has to say if it can play the file. When it can't, its words stand in
    /// its place: it shows only a struck-out mark.
    fn unknown(&mut self, cx: &mut Context<Self>) -> bool {
        let Shown::Open(host) = &self.shown else {
            return false;
        };
        match host.opened() {
            None => true,
            Some(Ok(())) => false,
            Some(Err(why)) => {
                // The system's own words are English and short: "Cannot Open".
                self.shown = Shown::Failed(tf!(
                    "系统的播放器打不开这个文件，可能不完整或坏了（{why}）",
                    "the system's player can't open this file, it may be cut short or broken ({why})"
                ));
                cx.notify();
                false
            }
        }
    }

    fn bar(&self, cx: &App) -> impl IntoElement + use<> {
        let (file, shown) = (self.file.clone(), self.file.clone());
        h_flex()
            .w_full()
            .flex_none()
            .flex_wrap()
            .px_4()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(Tone::Border.hsla(cx))
            .child(
                parts::secondary("video-system", t!("用播放器打开", "Open in player"), cx)
                    .on_click(move |_, _, cx| cx.open_with_system(&file)),
            )
            .child(
                parts::secondary("video-reveal", t!("在 Finder 里显示", "Show in Finder"), cx)
                    .on_click(move |_, _, cx| cx.reveal_path(&shown)),
            )
    }
}

impl Render for VideoPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.shown, Shown::Closed) {
            self.open(window, cx);
        }
        let body = match &self.shown {
            Shown::Open(host) => {
                let keys = host.focus_handle(cx);
                // In front of the player, which gets the press too: it takes no keys by itself.
                let press = div().absolute().inset_0().on_mouse_down(
                    MouseButton::Left,
                    move |_, window, cx| {
                        window.focus(&keys, cx);
                    },
                );
                div()
                    .relative()
                    .size_full()
                    .child(host.draw())
                    .child(press)
                    .into_any_element()
            }
            Shown::Closed => div().into_any_element(),
            Shown::Failed(why) => {
                let text = tf!("这里播放不了：{why}", "Can't play it here: {why}");
                let text = SharedString::from(text);
                div()
                    .id("video-failed")
                    .test_support()
                    .aria_label(text.clone())
                    .p_6()
                    .text_color(Tone::Muted.hsla(cx))
                    .child(text)
                    .into_any_element()
            }
        };
        let playing = matches!(self.shown, Shown::Open(_));
        v_flex().size_full().child(self.bar(cx)).child(
            div()
                .id("video-view")
                .test_support()
                // The space bar and the arrows are the player's.
                .key_context(PAGE)
                .flex_1()
                .min_h_0()
                .w_full()
                .when(playing, |d| d.bg(black()))
                .child(body),
        )
    }
}

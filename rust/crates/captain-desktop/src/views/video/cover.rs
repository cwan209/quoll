//! The covers of the videos in the chat. Each is made once, when its message is first drawn.

use std::path::PathBuf;
use std::sync::Arc;

use captain_web::video::{Cover, length};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, Global, Image, ImageFormat, ObjectFit, SharedString,
    TestSupportExt as _, black, div, img, px, white,
};

use super::host;
use crate::ui::file_kind;
use crate::ui::glyph::Glyph;
use crate::ui::tone::Tone;
use crate::views::home::beside;
use crate::views::reader::file::{Stamp, stamp};
use crate::{t, tf};

/// Every cover has this size from the start: the chat must not move when a picture comes.
const WIDE: f32 = 320.;
const HIGH: f32 = 180.;
/// Pixels, for a screen with two to the point.
const MOST: (u32, u32) = (640, 360);
/// Covers in memory, about 1 MB each.
const KEPT: usize = 40;

/// A video a message names, as it was when its file was looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub path: PathBuf,
    pub stamp: Option<Stamp>,
}

struct Made {
    of: Video,
    /// `None` while it is made, and for good when the system can't read the file.
    cover: Option<(Arc<Image>, SharedString)>,
}

#[derive(Default)]
#[allow(missing_debug_implementations)] // holds pictures
pub struct Covers {
    /// The one asked for last at the end.
    made: Vec<Made>,
}

struct Kept(Entity<Covers>);

impl Global for Kept {}

/// The app's covers, made on first use. They notify when one comes.
pub fn covers(cx: &mut App) -> Entity<Covers> {
    if let Some(kept) = cx.try_global::<Kept>() {
        return kept.0.clone();
    }
    let covers = cx.new(|_| Covers::default());
    cx.set_global(Kept(covers.clone()));
    covers
}

impl Covers {
    /// Begins to make the cover of `video` unless that has been done.
    fn want(&mut self, video: &Video, cx: &mut Context<Self>) {
        if self.made.iter().any(|m| m.of == *video) {
            return;
        }
        if self.made.len() >= KEPT
            && let Some((picture, _)) = self.made.remove(0).cover
        {
            // Not while a message is laid out.
            cx.defer(move |cx| picture.remove_asset(cx));
        }
        self.made.push(Made {
            of: video.clone(),
            cover: None,
        });
        Self::make(video.clone(), cx);
    }

    /// Makes it anew when the file was recorded again since its message was looked through.
    fn renew(video: &Video, cx: &mut Context<Self>) {
        if stamp(&video.path) != video.stamp {
            Self::make(video.clone(), cx);
        }
    }

    fn make(video: Video, cx: &mut Context<Self>) {
        let file = video.path.clone();
        let work = cx.background_spawn(async move { host::cover(&file, MOST) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| match made {
                Some(cover) => this.keep(&video, cover, cx),
                None => this.forget(&video, cx),
            });
        })
        .detach();
    }

    /// The file can't be read, or no longer: no picture of what it was.
    fn forget(&mut self, video: &Video, cx: &mut Context<Self>) {
        let made = self.made.iter_mut().find(|m| m.of == *video);
        if let Some((old, _)) = made.and_then(|m| m.cover.take()) {
            cx.defer(move |cx| old.remove_asset(cx));
            cx.notify();
        }
    }

    pub fn keep(&mut self, video: &Video, cover: Cover, cx: &mut Context<Self>) {
        if let Some(made) = self.made.iter_mut().find(|m| m.of == *video) {
            let picture = Image::from_bytes(ImageFormat::Png, cover.png);
            let now = (Arc::new(picture), length(cover.seconds).into());
            if let Some((old, _)) = made.cover.replace(now) {
                cx.defer(move |cx| old.remove_asset(cx));
            }
            cx.notify();
        }
    }
}

/// The cover of `video` with a play mark; a click plays it beside the chat.
pub fn cover(id: &str, video: &Video, cx: &mut App) -> AnyElement {
    let all = covers(cx);
    all.update(cx, |c, cx| c.want(video, cx));
    let made = all.read(cx).made.iter().find(|m| m.of == *video);
    let made = made.and_then(|m| m.cover.clone());
    let name = video.path.file_name().unwrap_or_default().to_string_lossy();
    let name = SharedString::from(name.into_owned());
    let (picture, length) = made.unzip();
    let of = video.clone();
    let picture_id = SharedString::from(format!("{id}-picture"));
    v_flex()
        .id(SharedString::from(id.to_owned()))
        .test_support()
        .aria_label(SharedString::from(match &length {
            Some(length) => tf!("视频 {name}，{length}", "Video {name}, {length}"),
            None => tf!("视频 {name}", "Video {name}"),
        }))
        .w(px(WIDE))
        .max_w_full()
        .gap_1()
        .cursor_pointer()
        .tooltip(|window, cx| {
            Tooltip::new(t!("在右边播放", "Play beside the chat")).build(window, cx)
        })
        .on_click(move |_, _, cx| {
            covers(cx).update(cx, |_, cx| Covers::renew(&of, cx));
            play(&of.path, cx);
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(HIGH))
                .rounded_md()
                .overflow_hidden()
                .bg(black())
                .hover(|s| s.opacity(0.85))
                .children(picture.map(|p| {
                    // Out of the flow, or an upright picture grows as high as its shape has it.
                    img(p)
                        .object_fit(ObjectFit::Contain)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .id(picture_id)
                        .test_support()
                }))
                .child(
                    h_flex()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .child(
                            h_flex()
                                .size_12()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(black().opacity(0.6))
                                .text_color(white())
                                .child(Glyph::Run.icon()),
                        ),
                )
                .children(length.map(|length| {
                    div()
                        .absolute()
                        .right_2()
                        .bottom_2()
                        .px_1()
                        .rounded_sm()
                        .bg(black().opacity(0.7))
                        .text_xs()
                        .text_color(white())
                        .child(length)
                })),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(Tone::Muted.hsla(cx))
                .child(name),
        )
        .into_any_element()
}

fn play(path: &std::path::Path, cx: &mut App) {
    if !beside::show_video(path.to_owned(), cx)
        && let Some(file) = file_kind::document(path)
    {
        cx.open_with_system(&file);
    }
}

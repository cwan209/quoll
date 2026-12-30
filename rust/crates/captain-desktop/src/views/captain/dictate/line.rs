//! What the microphone is doing: its button beside the box, and a line above the box.

use captain_voice::model::Source;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, SharedString, TestSupportExt as _, Window, div};

use super::{By, Dictation, Step};
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::{t, tf};

const MB: u64 = 1_000_000;

impl Dictation {
    /// The microphone, where the app can hear.
    pub(in super::super) fn button(this: &Entity<Self>, cx: &App) -> Option<Button> {
        let me = this.read(cx);
        me.ears.as_ref()?;
        let on = matches!(me.step, Step::Hearing(..));
        let this = this.clone();
        Some(
            parts::icon("captain-mic", Glyph::Mic, t!("说话", "Speak"), cx)
                .tooltip(t!(
                    "用说的：在输入框里按住 ⌥ 说，字会边说边出来。也可以点一下开始，再点一下结束",
                    "Speak instead: hold ⌥ in the box, and the words appear as you say them. Or click to begin and click to end"
                ))
                .when(on, |b| {
                    let red = Tone::Failed.hsla(cx);
                    let face = ButtonCustomVariant::new(cx)
                        .color(red)
                        .foreground(red)
                        .hover(red.opacity(0.22))
                        .active(red.opacity(0.32));
                    b.custom(face)
                })
                .on_click(move |_, window, cx| this.update(cx, |d, cx| d.click(window, cx))),
        )
    }

    fn doing(&self) -> Option<(String, Tone)> {
        let muted = |s: &str| Some((s.to_owned(), Tone::Muted));
        match &self.step {
            Step::Idle | Step::Held => {
                let (text, failed) = self.note.clone()?;
                Some((text, if failed { Tone::Caution } else { Tone::Muted }))
            }
            Step::Hearing(_, false) => muted(t!("正在打开麦克风…", "Opening the microphone…")),
            Step::Hearing(_, true) if self.preparing => Some((
                t!(
                    "● 正在听，尽管说。语音模型还在加载，字会晚一点出来",
                    "● Listening, go ahead. The speech model is still loading, so the words come a little later"
                )
                .into(),
                Tone::Failed,
            )),
            Step::Hearing(By::Key, true) => Some((
                t!(
                    "● 正在听，说完松开 ⌥",
                    "● Listening. Let go of ⌥ when you are done"
                )
                .into(),
                Tone::Failed,
            )),
            Step::Hearing(By::Button, true) => Some((
                t!(
                    "● 正在听，说完按回车或再点一下麦克风，Esc 不要了",
                    "● Listening. Press Enter or click the microphone when you are done, Esc to drop it"
                )
                .into(),
                Tone::Failed,
            )),
            Step::Writing(_) => muted(t!("再整句听一遍…", "Listening to all of it once more…")),
            Step::Offer => {
                let mb = self.ears.as_ref().map_or(0, |e| size(e.model));
                Some((
                    tf!(
                        "说话要先下载一个语音模型：{} MB，只下一次。你说的话只在这台电脑上处理，不会传出去。",
                        "Speaking needs a speech model first: {} MB, once. What you say is handled on this computer and never leaves it.",
                        mb
                    ),
                    Tone::Text,
                ))
            }
            Step::Getting(have, _) => {
                let mb = self.ears.as_ref().map_or(0, |e| size(e.model));
                Some((
                    tf!(
                        "正在下载语音模型：{} / {} MB",
                        "Downloading the speech model: {} / {} MB",
                        have / MB,
                        mb
                    ),
                    Tone::Muted,
                ))
            }
        }
    }
}

const fn size(model: Source) -> u64 {
    model.bytes / MB
}

impl Render for Dictation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((text, tone)) = self.doing() else {
            return div();
        };
        let rests = matches!(self.step, Step::Idle | Step::Held);
        let line = h_flex()
            .id("captain-voice")
            .test_support()
            .aria_label(SharedString::from(text.clone()))
            .pb_2()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(tone.hsla(cx))
                    .child(text),
            )
            .when(matches!(self.step, Step::Offer), |l| {
                l.child(
                    parts::secondary("captain-voice-get", t!("下载", "Download"), cx)
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| this.get(window, cx))),
                )
                .child(
                    parts::lesser("captain-voice-no", t!("不用了", "Not now"), cx)
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.step = Step::Idle;
                            cx.notify();
                        })),
                )
            })
            .when(matches!(self.step, Step::Getting(..)), |l| {
                l.child(
                    parts::lesser("captain-voice-stop", t!("停下", "Stop"), cx)
                        .small()
                        .on_click(cx.listener(|this, _, _, _| this.stop_getting())),
                )
            })
            .when(rests, |l| {
                l.child(
                    parts::dismiss("captain-voice-close", cx).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.note = None;
                            cx.notify();
                        },
                    )),
                )
            });
        div().child(line)
    }
}

//! Whether what is written in a [`Tone`] can be read, light and dark.
#![cfg(any(target_os = "macos", captain_desktop_linux))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use captain_desktop::app::shell::{self, DarkMode, LightMode};
use captain_desktop::ui::appearance;
use captain_desktop::ui::tone::Tone;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{Hsla, Rgba, TestAppContext};

/// The tones words are written in.
const WORDS: [Tone; 12] = [
    Tone::Text,
    Tone::Muted,
    Tone::Failed,
    Tone::Waiting,
    Tone::Success,
    Tone::Merged,
    Tone::Running,
    Tone::Caution,
    Tone::Part(0),
    Tone::Part(1),
    Tone::Part(2),
    Tone::Part(3),
];

fn over(c: Hsla, under: Rgba) -> Rgba {
    let c = Rgba::from(c);
    let mix = |a: f32, b: f32| a.mul_add(c.a, b * (1. - c.a));
    Rgba {
        r: mix(c.r, under.r),
        g: mix(c.g, under.g),
        b: mix(c.b, under.b),
        a: 1.,
    }
}

fn light(c: Rgba) -> f32 {
    let part = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.0722f32.mul_add(part(c.b), 0.2126f32.mul_add(part(c.r), 0.7152 * part(c.g)))
}

/// WCAG's contrast of `text` on `ground`, 1 to 21: 4.5 is its least for words, 3 for large ones.
fn contrast(text: Rgba, ground: Rgba) -> f32 {
    let (a, b) = (light(text), light(ground));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A warning in the light theme's yellow had 1.9 (12/28).
#[gpui_kit::test]
fn every_tone_that_colours_words_can_be_read(cx: &mut TestAppContext) {
    let home = tempfile::tempdir().unwrap();
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        appearance::install(appearance::path(home.path()), cx);
        shell::install(cx);
    });
    for dark in [false, true] {
        cx.update(|cx| {
            if dark {
                cx.dispatch_action(&DarkMode);
            } else {
                cx.dispatch_action(&LightMode);
            }
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let white = Rgba {
                r: 1.,
                g: 1.,
                b: 1.,
                a: 1.,
            };
            let page = over(Tone::Background.hsla(cx), white);
            let card = over(Tone::Surface.hsla(cx), page);
            let chosen = over(Tone::Selected.hsla(cx), card);
            let off = contrast(over(cx.theme().switch, chosen), chosen);
            assert!(off >= 3., "a switch that is off, dark {dark}: {off:.1}");
            for tone in WORDS {
                let on = |ground| contrast(over(tone.hsla(cx), ground), ground);
                for (ground, least) in [(page, 4.5), (card, 4.5), (chosen, 3.)] {
                    let got = on(ground);
                    assert!(got >= least, "{tone:?}, dark {dark}: {got:.1}, not {least}");
                }
            }
        });
    }
}

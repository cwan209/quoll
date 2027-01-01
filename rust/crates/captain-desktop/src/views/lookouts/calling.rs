//! What a lookout calls for, drawn whole: what is wrong, since when, why most likely, and what to do
//! about it in one press. Also the card that says it cannot see its page.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, Hsla, PathBuilder, SharedString, TestSupportExt as _, canvas, div,
    point, px, relative,
};

use super::act;
use super::cards::{blind_since, blind_words};
use super::chart::{drawn, number};
use super::when;
use crate::store::model::{About, Chart, Sighting};
use crate::t;
use crate::tf;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::asks::card::{Act, Card};

const CHART_H: f32 = 128.;
const LABELS: f32 = 76.;

/// The card `c` of a lookout, for the lookout's page.
pub fn card(c: &Card, about: About<'_>, cx: &App) -> AnyElement {
    let amber = Tone::Waiting.hsla(cx);
    let frame = v_flex()
        .id(SharedString::from(format!("lookout-card-{}", c.ask_id)))
        .test_support()
        .aria_label(SharedString::from(c.body.join("\n")))
        .w_full()
        .p_6()
        .gap_4()
        .rounded_xl()
        .border_1()
        .border_color(amber.opacity(0.45))
        .bg(Tone::Background.hsla(cx).blend(amber.opacity(0.06)));
    match about {
        About::Blind(l, b) => frame
            .child(title(blind_since(b)))
            .child(div().whitespace_normal().child(blind_words(l, b))),
        About::Call(_, s) => frame.child(head(s, cx)).children(finding(s, cx)),
    }
    .child(buttons(c, cx))
    .into_any_element()
}

fn title(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .text_xl()
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_normal()
        .child(text.into())
}

fn head(s: &Sighting, cx: &App) -> impl IntoElement {
    h_flex()
        .items_start()
        .gap_4()
        .child(title(s.headline().to_owned()))
        .child(
            div()
                .flex_none()
                .pt_1()
                .text_sm()
                .text_color(Tone::Muted.hsla(cx))
                .child(tf!("{} 看到", "seen {}", when(&s.seen_at))),
        )
}

fn finding(s: &Sighting, cx: &App) -> Vec<AnyElement> {
    let Some(t) = &s.triage else {
        return vec![
            line(t!("为什么", "Why"), &s.why, None, cx),
            line(
                t!("原因", "Cause"),
                t!("还没查出来", "Not found yet"),
                None,
                cx,
            ),
        ];
    };
    let mut out: Vec<AnyElement> = t.chart.iter().filter_map(|c| plot(c, cx)).collect();
    let evidence = t.evidence.as_deref();
    match (&t.cause, evidence) {
        (Some(c), e) => out.push(line(t!("多半因为", "Most likely"), c, e, cx)),
        (None, Some(e)) => out.push(line(t!("看到的", "What it found"), e, None, cx)),
        (None, None) => {}
    }
    let said = [
        (t!("建议", "Suggested"), &t.suggest),
        (t!("还不确定", "Not sure of"), &t.unsure),
    ];
    for (label, text) in said {
        out.extend(text.iter().map(|text| line(label, text, None, cx)));
    }
    out
}

fn line(label: &'static str, text: &str, more: Option<&str>, cx: &App) -> AnyElement {
    let muted = Tone::Muted.hsla(cx);
    h_flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .flex_none()
                .w(px(LABELS))
                .text_color(muted)
                .child(label),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().whitespace_normal().child(text.to_owned()))
                .children(more.map(|m| {
                    div()
                        .whitespace_normal()
                        .text_sm()
                        .text_color(muted)
                        .child(m.to_owned())
                })),
        )
        .into_any_element()
}

/// One red line, the grey ground it stands on, and the amber mark of what changed.
fn plot(c: &Chart, cx: &App) -> Option<AnyElement> {
    let d = drawn(c)?;
    let (red, amber) = (Tone::Failed.hsla(cx), Tone::Waiting.hsla(cx));
    let (grey, muted) = (Tone::Border.hsla(cx), Tone::Muted.hsla(cx));
    let (line, mark) = (d.line.clone(), d.mark);
    let lines = canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let at = |(x, y): (f32, f32)| {
                point(
                    b.origin.x + b.size.width * x,
                    b.origin.y + b.size.height * (1. - y),
                )
            };
            let mut stroke = |points: &[(f32, f32)], width: f32, dash: bool, color: Hsla| {
                let mut p = PathBuilder::stroke(px(width));
                if dash {
                    p = p.dash_array(&[px(4.), px(4.)]);
                }
                for (i, xy) in points.iter().enumerate() {
                    if i == 0 {
                        p.move_to(at(*xy));
                    } else {
                        p.line_to(at(*xy));
                    }
                }
                if let Ok(path) = p.build() {
                    window.paint_path(path, color);
                }
            };
            stroke(&[(0., 0.), (1., 0.)], 1., false, grey);
            stroke(&[(0., 1.), (1., 1.)], 1., false, grey);
            if let Some(x) = mark {
                stroke(&[(x, 0.), (x, 1.)], 1.5, true, amber);
            }
            stroke(&line, 2.5, false, red);
        },
    );
    let first = c.points.first()?.at.clone();
    let last = c.points.last()?.at.clone();
    let side = |v: f64| div().child(format!("{}{}", number(v), c.unit));
    let said = mark.zip(c.mark.as_ref()).map(|(x, m)| {
        let words = div()
            .absolute()
            .top(px(-22.))
            .text_color(amber)
            .whitespace_nowrap()
            .child(format!("{} {}", m.at, m.text));
        // On the side with more room.
        if x > 0.5 {
            words.right(relative(1. - x))
        } else {
            words.left(relative(x))
        }
    });
    Some(
        v_flex()
            .gap_1()
            .text_sm()
            .text_color(muted)
            .child(div().text_color(red).child(c.label.clone()))
            .child(
                h_flex()
                    .mt_4()
                    .gap_3()
                    .items_start()
                    .child(
                        v_flex()
                            .flex_none()
                            .h(px(CHART_H))
                            .justify_between()
                            .items_end()
                            .child(side(d.top).mt(px(-9.)))
                            .child(side(0.).mb(px(-9.))),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .relative()
                                    .h(px(CHART_H))
                                    .child(lines.size_full())
                                    .children(said),
                            )
                            .child(h_flex().justify_between().child(first).child(last)),
                    ),
            )
            .into_any_element(),
    )
}

/// As in 等你处理, without the way here; what it should not call for stands apart at the end.
fn buttons(c: &Card, cx: &App) -> impl IntoElement {
    let shown = c.buttons.iter();
    let shown = shown.filter(|b| !matches!(b.act, Act::OpenLookout(_)));
    h_flex()
        .flex_wrap()
        .gap_2()
        .children(shown.enumerate().map(|(i, b)| {
            let id = SharedString::from(format!("lookout-do-{i}"));
            let label = b.label.clone();
            let teaches = matches!(&b.act, Act::Call(s) if s.call.method == "lookout.teach");
            let button = match (i, teaches) {
                (0, _) => parts::primary(id, label),
                (_, true) => parts::quiet(id, label).text_color(Tone::Muted.hsla(cx)),
                _ => parts::lesser(id, label, cx),
            };
            let (c, b) = (c.clone(), b.clone());
            div()
                .when(teaches, gpui_kit::Styled::ml_auto)
                .child(button.on_click(parts::once(move |_, _, cx| act::press(&c, &b, cx))))
        }))
}

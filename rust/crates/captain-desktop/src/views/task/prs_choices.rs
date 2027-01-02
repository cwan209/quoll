//! What the agents decided that the person never said, under a PR that waits for 确认合并: the moment
//! at which it can still be changed (Luke 1/2). The code page has the same list ([`choices`]).
//! Nothing waits for it and nothing is asked: without any, the two buttons stand there alone.
//!
//! [`choices`]: crate::views::code::choices

use captain_client::CallOptions;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, SharedString, TestSupportExt as _, div, rems,
};
use serde::Deserialize as _;
use serde_json::json;

use super::prs::{Act, Row};
use super::prs_view::PrStrip;
use crate::app::routes::{Route, TaskTab};
use crate::app::{nav, strip};
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::call::Call;
use crate::views::code::choices::Choice;
use crate::views::code::model::DiffResult;
use crate::views::code::review::{Draft, Side, Spot, send_call};
use crate::views::failed;
use crate::{t, tf};

/// Those of the PR whose merge was asked about last.
#[derive(Debug, Default)]
pub(super) struct Decided {
    url: String,
    list: Vec<Choice>,
}

/// The comment that asks for the other way, at the line that does it.
fn wish(c: &Choice) -> Call {
    let draft = Draft {
        at: Spot {
            path: c.path.clone(),
            side: Side::New,
            line: c.line,
            end_line: c.line,
        },
        quote: c.text.clone(),
        body: tf!("改成：{}", "Change it to: {}", c.instead),
        ..Draft::default()
    };
    send_call(&c.task_id, &[draft])
}

impl PrStrip {
    /// 合并 was pressed for `url`.
    pub(super) fn ask_decided(&mut self, url: &str, cx: &mut Context<Self>) {
        self.decided = Decided {
            url: url.to_owned(),
            list: Vec::new(),
        };
        let of = self.prs.items.iter().find(|p| p.url == url);
        let task = of.map_or_else(|| self.task.clone(), |p| p.task_id.clone());
        let store = self.store.read(cx);
        let params = json!({"taskId": task});
        let got = store.call("code.diff", &params, &CallOptions::default(), cx);
        let url = url.to_owned();
        cx.spawn(async move |this, cx| {
            // A help, not a condition: without an answer the merge is as it was.
            let Ok(d) = got.await.map(DiffResult::deserialize) else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let (true, Ok(d)) = (this.decided.url == url, d) {
                    // One whose file is not in the change any more was taken back since.
                    let there = |c: &Choice| d.files.iter().any(|f| f.path == c.path);
                    this.decided.list = d.choices.iter().filter(|c| there(c)).cloned().collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Under the row of a PR that asks for the second press.
    pub(super) fn decided(&self, r: &Row, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Act::Open(url) = &r.act else { return None };
        if !self.asks_about(r) || self.decided.url != *url || self.decided.list.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = (self.decided.list.iter().enumerate())
            .map(|(n, c)| self.decision(n, c, cx))
            .collect();
        let title = t!("你没说过，它替你定的", "Decided without asking you");
        Some(
            v_flex()
                .id("pr-decided")
                .test_support()
                .aria_label(title)
                .mt_2()
                .p_2()
                .gap_1()
                .rounded_md()
                .bg(Tone::Selected.hsla(cx).opacity(0.5))
                .child(
                    h_flex()
                        .gap_2()
                        .text_sm()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(
                            div()
                                .text_xs()
                                .text_color(Tone::Muted.hsla(cx))
                                .child(t!("可能没列全", "There may be more")),
                        ),
                )
                .children(rows)
                .into_any_element(),
        )
    }

    fn decision(&self, n: usize, c: &Choice, cx: &mut Context<Self>) -> AnyElement {
        let id = |what: &str| SharedString::from(format!("pr-decided-{what}-{n}"));
        let name = c.path.rsplit('/').next().unwrap_or(&c.path);
        let place = format!("{name}:{}", c.line);
        let to = Route::Task {
            id: self.task.clone(),
            tab: TaskTab::Code,
        };
        let change = (!c.instead.is_empty()).then(|| {
            let c = c.clone();
            parts::secondary(id("change"), t!("让它改", "Change it"), cx)
                .xsmall()
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.click_count() == 1 {
                        this.change(&c, cx);
                    }
                }))
        });
        h_flex()
            .id(id("row"))
            .test_support()
            .aria_label(tf!("{}，在 {place}", "{}, in {place}", c.what))
            .gap_2()
            .py_1()
            .child(words(c, cx))
            .child(
                parts::quiet(id("place"), place)
                    .xsmall()
                    .on_click(move |_, _, cx| nav::go(to.clone(), cx)),
            )
            .children(change)
            .into_any_element()
    }

    /// The merge is off: what it would have merged is about to change.
    fn change(&mut self, c: &Choice, cx: &mut Context<Self>) {
        self.pressed.take_back();
        self.decided = Decided::default();
        cx.notify();
        let call = wish(c);
        let store = self.store.read(cx);
        let reply = store.call(call.method, &call.params, &CallOptions::default(), cx);
        let task = cx.spawn(async move |_, cx| {
            let reply = reply.await;
            cx.update(|cx| match &reply {
                Ok(_) => strip::say(
                    t!(
                        "已经让它改了，改好再合并",
                        "Asked for the change; merge once it is in"
                    ),
                    cx,
                ),
                Err(e) => strip::failed(failed(t!("让它改", "Change it"), e), cx),
            });
        });
        strip::send(task, cx);
    }
}

fn words(c: &Choice, cx: &App) -> impl IntoElement + use<> {
    let other = (!c.instead.is_empty()).then(|| {
        div().text_xs().text_color(Tone::Muted.hsla(cx)).child(tf!(
            "也可以：{}",
            "Or: {}",
            c.instead
        ))
    });
    v_flex()
        .flex_1()
        .min_w(rems(8.))
        .whitespace_normal()
        .text_sm()
        .child(c.what.clone())
        .children(other)
}

//! One lookout's page: the switch, what it calls for right now, the rule in the person's words, and
//! what it saw, so that they can see it was right to stay silent.

use captain_client::CallOptions;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Entity, FontWeight, ScrollHandle, SharedString, Subscription,
    TestSupportExt as _, Window, div, px,
};
use serde_json::json;

use super::toggle::toggle;
use super::{
    Shown, act, calling, dot, finding_out, in_short, outcome, parse, runs, stands, taught, teach,
    week, when,
};
use crate::app::nav;
use crate::app::routes::Route;
use crate::store::model::{About, Data, Sighting, Watched};
use crate::ui::glyph::Glyph;
use crate::ui::tone::Tone;
use crate::ui::{parts, scroll};
use crate::views::asks::{card, held};
use crate::views::status::Status;
use crate::views::{Call, failed};
use crate::{t, tf};

/// Rows before the rest is folded.
const FIRST: usize = 5;
const WIDE: f32 = 880.;

pub fn page(route: &Route, _: &mut Window, cx: &mut App) -> AnyView {
    let id = match route {
        Route::Lookout { id } => id.clone(),
        _ => String::new(),
    };
    cx.new(|cx| LookoutPage::new(id, cx)).into()
}

#[allow(missing_debug_implementations)] // holds entities
pub struct LookoutPage {
    id: String,
    shown: Option<Shown>,
    error: Option<SharedString>,
    /// The rule being reworded.
    editing: Option<Entity<TextareaState>>,
    whole: bool,
    /// 删掉 was pressed: what it saw goes for good, so it asks once more.
    removing: bool,
    seen: Option<u64>,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl LookoutPage {
    fn new(id: String, cx: &mut Context<Self>) -> Self {
        let store = nav::store(cx);
        let answers = held::answers(cx);
        let subs = vec![
            cx.observe(&store, |this, _, cx| {
                this.load(cx);
                cx.notify();
            }),
            cx.observe(&answers, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            id,
            shown: None,
            error: None,
            editing: None,
            whole: false,
            removing: false,
            seen: None,
            scroll: ScrollHandle::new(),
            _subs: subs,
        };
        this.load(cx);
        this
    }

    /// Reads what it saw, when there is news of a lookout.
    fn load(&mut self, cx: &mut Context<Self>) {
        let store = nav::store(cx);
        let store = store.read(cx);
        let news = Some(store.data().news("lookout"));
        if news == self.seen || !store.data().connected {
            return;
        }
        self.seen = news;
        let params = json!({"id": self.id, "limit": 200});
        let reply = store.call("lookout.get", &params, &CallOptions::default(), cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                let read = reply
                    .map_err(|e| failed(t!("读取", "Loading"), &e))
                    .and_then(parse);
                match read {
                    Ok(shown) => {
                        this.shown = Some(shown);
                        this.error = None;
                    }
                    Err(e) => this.error = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn edit(&mut self, rule: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .default_value(rule)
        });
        state.update(cx, |s, cx| s.focus(window, cx));
        self.editing = Some(state);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(words) = self.editing.as_ref().map(|e| e.read(cx).value()) else {
            return;
        };
        let words = words.trim();
        if words.is_empty() {
            return;
        }
        let store = nav::store(cx);
        let field = (store.read(cx).data().lookout(&self.id))
            .map_or("callWhen", |w| super::rule(&w.lookout).1);
        let call = Call::new("lookout.set", json!({"id": self.id, field: words}));
        let this = cx.weak_entity();
        let close = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.editing = None;
                cx.notify();
            });
        };
        act::make(&call, t!("保存", "Saving"), close, cx);
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if !self.removing {
            self.removing = true;
            return cx.notify();
        }
        let call = Call::new("lookout.remove", json!({"id": self.id})).confirmed();
        act::make(
            &call,
            t!("删掉", "Delete"),
            |cx| nav::go(Route::Home, cx),
            cx,
        );
    }

    fn head(w: &Watched, stands: SharedString, cx: &App) -> impl IntoElement + use<> {
        let l = &w.lookout;
        let starts = (l.then.is_some() && !l.call_when.is_empty()).then(|| in_short(l));
        let lines = starts.into_iter().chain(runs(l)).enumerate();
        let url = w.lookout.url.clone();
        let muted = Tone::Muted.hsla(cx);
        h_flex()
            .items_start()
            .gap_4()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .id("lookout-name")
                            .test_support()
                            .aria_label(SharedString::from(w.lookout.name.clone()))
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(w.lookout.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .text_color(muted)
                            .child(
                                div()
                                    .id("lookout-stands")
                                    .test_support()
                                    .aria_label(stands.clone())
                                    .child(stands),
                            )
                            .when(!url.is_empty(), |d| {
                                d.child(
                                    parts::icon(
                                        "lookout-open",
                                        Glyph::External,
                                        t!("打开这个网页", "Open the page"),
                                        cx,
                                    )
                                    .xsmall()
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                                )
                            }),
                    )
                    .children(lines.map(|(i, r)| {
                        div()
                            .id(("lookout-runs", i))
                            .test_support()
                            .aria_label(SharedString::from(r.clone()))
                            .text_sm()
                            .text_color(muted)
                            .whitespace_normal()
                            .child(r)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .pt_1()
                    .child(toggle("page-switch", w, cx).large()),
            )
    }

    /// 什么时候叫我, in words; a press makes them a box.
    fn rule(&self, w: &Watched, cx: &Context<Self>) -> AnyElement {
        let (label, _, words) = super::rule(&w.lookout);
        let label = section(label, cx);
        if let Some(state) = &self.editing {
            return v_flex()
                .gap_2()
                .child(label)
                .child(
                    div()
                        .id("lookout-rule-box")
                        .test_support()
                        .child(Textarea::new(state)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            parts::primary("lookout-save", t!("保存", "Save"))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        )
                        .child(
                            parts::lesser("lookout-cancel", t!("取消", "Cancel"), cx).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.editing = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element();
        }
        let words = words.to_owned();
        let rule = words.clone();
        v_flex()
            .gap_2()
            .child(label)
            .child(
                h_flex()
                    .id("lookout-rule")
                    .test_support()
                    .aria_label(SharedString::from(words.clone()))
                    .px_4()
                    .py_3()
                    .gap_3()
                    .rounded_lg()
                    .bg(Tone::Surface.hsla(cx))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit(rule.clone(), window, cx);
                    }))
                    .child(div().flex_1().min_w_0().whitespace_normal().child(words))
                    .child(Glyph::Edit.icon().small().text_color(Tone::Muted.hsla(cx))),
            )
            .into_any_element()
    }

    fn cards(&self, d: &Data, cx: &App) -> Vec<AnyElement> {
        let mine = |a: &About<'_>| {
            let (About::Call(l, _) | About::Blind(l, _)) = a;
            l.id == self.id && l.on
        };
        d.asks()
            .filter(|a| !held::is_away(&a.id, cx))
            .filter_map(|a| Some((a, d.lookout_of(&a.id).filter(mine)?)))
            .map(|(a, about)| calling::card(&card::card(d, a), about, cx))
            .collect()
    }

    fn row(i: usize, s: &Sighting, again: bool, hands_on: bool, cx: &App) -> AnyElement {
        let muted = Tone::Muted.hsla(cx);
        let group = SharedString::from(format!("seen-{i}"));
        let url = s.url.clone();
        let store = nav::store(cx);
        let d = store.read(cx).data();
        let task = (s.task_id.as_deref()).and_then(|id| d.node(id));
        let (said, dot) = match task {
            _ if hands_on && s.earlier => (t!("没有开始做", "Not started").to_owned(), Tone::Muted),
            Some(n) => {
                let status = Status::of(d, n);
                (status.label().to_owned(), status.tone())
            }
            None if hands_on && s.task_id.is_some() => (
                t!("任务已经不在了", "Its task is gone").to_owned(),
                Tone::Muted,
            ),
            None => (outcome(s), dot(s)),
        };
        let said = if again {
            tf!("又来了，{said}", "Again: {said}")
        } else {
            said
        };
        let opens = task.map(|n| Route::opening(d, &n.id));
        let button = teach(s).filter(|_| !hands_on).map(|(label, call)| {
            let id = SharedString::from(format!("teach-{i}"));
            let b = parts::secondary(id, label, cx).small();
            parts::on_hover(b, group.clone()).on_click(move |_, _, cx| {
                act::make(&call, label, |_| {}, cx);
            })
        });
        h_flex()
            .id(group.clone())
            .group(group)
            .test_support()
            .aria_label(SharedString::from(format!("{} {said}", s.title)))
            .min_h(px(44.))
            .py_2()
            .gap_3()
            .border_b_1()
            .border_color(Tone::Border.hsla(cx))
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded_full()
                    .bg(dot.hsla(cx)),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(112.))
                    .text_sm()
                    .text_color(muted)
                    .child(if s.earlier {
                        // When it was first read says nothing of when it happened.
                        t!("打开前就有", "Before").to_owned()
                    } else {
                        when(&s.seen_at)
                    }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap_x_3()
                    .child(
                        div()
                            .id(SharedString::from(format!("seen-{i}-title")))
                            .test_support()
                            .whitespace_normal()
                            .when(opens.is_some() || url.is_some(), |div| {
                                div.cursor_pointer()
                                    .hover(gpui_kit::Styled::underline)
                                    .on_click(move |_, _, cx| match (&opens, &url) {
                                        (Some(task), _) => nav::go(task.clone(), cx),
                                        (None, Some(url)) => cx.open_url(url),
                                        (None, None) => {}
                                    })
                            })
                            .child(s.title.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .whitespace_normal()
                            .child(said),
                    ),
            )
            .children(button.map(|b| div().flex_none().child(b)))
            .children(
                taught(s)
                    .filter(|_| teach(s).is_none() && !hands_on)
                    .map(|words| div().flex_none().text_sm().text_color(muted).child(words)),
            )
            .into_any_element()
    }

    fn seen(&self, shown: &Shown, on: bool, cx: &Context<Self>) -> AnyElement {
        let all = &shown.sightings;
        let head = if on {
            week(shown, jiff::Timestamp::now().as_second())
        } else {
            t!("关掉之前看到的", "Seen before it was turned off").to_owned()
        };
        let most = if self.whole { all.len() } else { FIRST };
        let rest = all.len().saturating_sub(most);
        v_flex()
            .child(
                div()
                    .id("lookout-week")
                    .test_support()
                    .aria_label(SharedString::from(head.clone()))
                    .pb_1()
                    .child(section(head, cx)),
            )
            .children(all.iter().take(most).enumerate().map(|(i, s)| {
                // Newest first: the same thing further down went on before.
                let again = all
                    .iter()
                    .skip(i + 1)
                    .any(|o| !s.key.is_empty() && o.key == s.key);
                Self::row(i, s, again, shown.lookout.then.is_some(), cx)
            }))
            .when(rest > 0, |d| {
                let more = tf!("还有 {rest} 件", "{rest} more");
                let more = parts::quiet("lookout-more", more).text_color(Tone::Muted.hsla(cx));
                d.child(
                    h_flex()
                        .pt_2()
                        .child(more.on_click(cx.listener(|this, _, _, cx| {
                            this.whole = true;
                            cx.notify();
                        }))),
                )
            })
            .into_any_element()
    }
}

fn section(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_sm()
        .text_color(Tone::Muted.hsla(cx))
        .child(text.into())
}

impl Render for LookoutPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = nav::store(cx);
        let d = store.read(cx).data();
        let error = self.error.clone().map(|e| {
            div()
                .id("lookout-error")
                .test_support()
                .aria_label(e.clone())
                .text_color(Tone::Failed.hsla(cx))
                .child(e)
        });
        let Some(w) = d.lookout(&self.id) else {
            let gone = t!("这个已经删掉了", "This one is deleted");
            let gone = d.loaded.then(|| parts::empty(gone, "", cx));
            return v_flex().size_full().children(gone).into_any_element();
        };
        let on = w.lookout.on;
        let finds = (self.shown.iter()).any(|s| s.sightings.iter().any(finding_out));
        let at_work = (self.shown.iter().flat_map(|s| &s.sightings))
            .filter_map(|s| d.node(s.task_id.as_deref()?))
            .filter(|n| matches!(Status::of(d, n), Status::Running | Status::Verifying))
            .count();
        let says = match at_work {
            n if n > 0 && on => {
                SharedString::from(tf!("开着，{n} 件正在做", "On, {n} being worked on"))
            }
            _ => stands(w, finds).into(),
        };
        let seen = (self.shown.as_ref()).filter(|s| !s.sightings.is_empty() || on);
        let remove = if self.removing {
            t!(
                "真的删掉，看到的和登录都不留",
                "Delete it for good, with its sign-in"
            )
        } else {
            t!("删掉", "Delete")
        };
        let column = v_flex()
            .w_full()
            .max_w(px(WIDE))
            .mx_auto()
            .gap_8()
            .child(Self::head(w, says, cx))
            .children(self.cards(d, cx))
            .child(
                v_flex()
                    .gap_8()
                    .when(!on, |d| d.opacity(0.6))
                    .child(self.rule(w, cx))
                    .children(seen.map(|s| self.seen(s, on, cx)))
                    .children(error),
            )
            .child(
                h_flex().child(
                    parts::quiet("lookout-remove", remove)
                        .small()
                        .text_color(Tone::Muted.hsla(cx))
                        .on_click(parts::once(cx.listener(|this, _, _, cx| this.remove(cx)))),
                ),
            );
        div()
            .id("lookout-page")
            .test_support()
            .size_full()
            .child(scroll::page(
                &self.scroll,
                div().id("lookout-scroll").px_8().py_10().child(column),
            ))
            .into_any_element()
    }
}

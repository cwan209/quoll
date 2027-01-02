//! The lines that say what happened while the person was away ([`away`]), in the chat where it stood
//! when they came back: it moves up with the messages, so there is nothing to close. What Quoll said
//! in that time about finished tasks is folded into them.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, SharedString, Subscription, TestSupportExt as _, div, px,
    rems,
};

use super::super::away::{self, About, News, SPELLED_OUT, Span};
use super::super::chat::{Line, Who};
use super::super::list::Row;
use super::CaptainPanel;
use super::pr_list::unfold;
use crate::app::here::Here;
use crate::app::routes::Route;
use crate::app::{nav, notes};
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::views::sidebar::kept;
use crate::views::sidebar::prs::not_merged;
use crate::views::sidebar::view::prs::Latest;
use crate::views::task::prs;
use crate::{t, tf};

/// The absence the person came back from last.
#[derive(Debug, Default)]
pub(super) struct Absence {
    span: Span,
    /// A question came in it.
    asked: bool,
    done: BTreeSet<String>,
    /// The turns whose messages these lines say again, and whether the person wants to read them.
    told: HashSet<String>,
    open: bool,
}

impl Absence {
    fn has_news(&self) -> bool {
        self.asked || !self.done.is_empty()
    }

    /// Whether it says what these lines say.
    fn repeats(&self, line: &Line) -> bool {
        let (from, to) = self.span;
        let then = line.at.is_some_and(|at| (from..=to).contains(&at));
        then && line.who == Who::Captain && !self.done.is_empty() && self.told.contains(&line.turn)
    }
}

/// A finished task with its PRs that are not in yet.
struct Finished {
    about: About,
    prs: Vec<prs::Row>,
}

/// The lines, ready to draw under one of the messages.
#[allow(missing_debug_implementations)] // holds a closure
pub struct Block {
    /// How many messages stand over it.
    pub after: usize,
    span: Span,
    news: News,
    finished: Vec<Finished>,
    last_words: Option<String>,
    /// How many of Quoll's messages are folded into it.
    folded: usize,
    open: bool,
    toggle: Arc<dyn Fn(&mut App)>,
}

fn tag(words: &'static str, tone: Tone, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .w(rems(4.5))
        .text_color(tone.hsla(cx))
        .child(words)
        .into_any_element()
}

fn bold(title: &str) -> gpui_kit::Div {
    let title = SharedString::from(title.to_owned());
    div().font_weight(FontWeight::SEMIBOLD).child(title)
}

fn muted(text: String, cx: &App) -> gpui_kit::Div {
    div()
        .text_color(Tone::Muted.hsla(cx))
        .child(SharedString::from(text))
}

/// That so many are not spelled out.
fn more(all: usize, cx: &App) -> Option<gpui_kit::Div> {
    let left = all.checked_sub(SPELLED_OUT).filter(|n| *n > 0)?;
    Some(muted(tf!("还有 {left} 个", "{left} more"), cx))
}

impl Block {
    pub fn draw(&self, cx: &App) -> AnyElement {
        let rule = || div().flex_1().h(px(1.)).bg(Tone::Border.hsla(cx));
        let gone = tf!(
            "你离开了 {}",
            "You were away for {}",
            away::how_long(self.span)
        );
        let line = h_flex()
            .id("away-line")
            .test_support()
            .aria_label(SharedString::from(gone.clone()))
            .w_full()
            .gap_3()
            .text_sm()
            .child(rule())
            .child(muted(gone, cx))
            .child(rule());
        let parts = [self.to_decide(cx), self.done(cx), self.going(cx)];
        let parts = parts.into_iter().flatten().enumerate().map(|(i, part)| {
            part.when(i > 0, |p| {
                p.border_t_1().border_color(Tone::Border.hsla(cx))
            })
        });
        let blue = Tone::Series(0).hsla(cx);
        let card = v_flex()
            .id("away-news")
            .test_support()
            .w_full()
            .px_4()
            .py_1()
            .rounded_lg()
            .border_1()
            .border_color(blue.opacity(0.3))
            .bg(blue.opacity(0.06))
            .text_sm()
            .children(parts)
            .children(self.what_quoll_said(cx));
        v_flex()
            .w_full()
            .pt_4()
            .pb_2()
            .gap_3()
            .child(line)
            .child(card)
            .into_any_element()
    }

    fn part(tag: AnyElement, words: impl IntoElement) -> gpui_kit::Div {
        let words = div().flex_1().min_w_0().child(words);
        h_flex()
            .w_full()
            .items_start()
            .py_2()
            .gap_2()
            .child(tag)
            .child(words)
    }

    fn to_decide(&self, cx: &App) -> Option<gpui_kit::Div> {
        let all = &self.news.to_decide;
        if all.is_empty() {
            return None;
        }
        let rows = all.iter().take(SPELLED_OUT).enumerate().map(|(i, a)| {
            let id = a.id.clone();
            let look = t!("去看", "Look");
            let go = parts::primary(SharedString::from(format!("away-look-{i}")), look).small();
            h_flex()
                .gap_2()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .when(!a.title.is_empty(), |v| v.child(bold(&a.title)))
                        .child(SharedString::from(a.words.clone())),
                )
                .child(go.on_click(move |_, _, cx| {
                    let d = nav::store(cx).read(cx).data();
                    let to = notes::target(&format!("{}{id}", notes::ASK), d);
                    nav::go(to, cx);
                }))
        });
        let words = v_flex()
            .gap_2()
            .children(rows)
            .children(more(all.len(), cx));
        Some(Self::part(
            tag(t!("要你定", "To decide"), Tone::Waiting, cx),
            words,
        ))
    }

    fn done(&self, cx: &App) -> Option<gpui_kit::Div> {
        if self.finished.is_empty() {
            return None;
        }
        let tasks = self.finished.iter().take(SPELLED_OUT).map(|f| {
            let id = f.about.id.clone();
            let title = bold(&f.about.title)
                .id(SharedString::from(format!("away-done-{id}")))
                .test_support()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let d = nav::store(cx).read(cx).data();
                    nav::go(Route::opening(d, &id), cx);
                });
            let prs = f.prs.iter().filter_map(|r| Self::pr(r, cx));
            h_flex().flex_wrap().gap_x_2().child(title).children(prs)
        });
        let rows: Vec<&prs::Row> = self.finished.iter().flat_map(|f| &f.prs).collect();
        // "Open" alone does not say that it waits to be merged.
        let word = |r: &prs::Row| {
            if r.plain {
                not_merged().to_owned()
            } else {
                r.state.0.clone()
            }
        };
        let state = rows.first().map(|r| word(r));
        let same = state.filter(|s| rows.iter().all(|r| word(r) == *s));
        let same = same.map(|s| {
            let low = s.to_lowercase();
            if rows.len() == 1 {
                s
            } else {
                tf!("都{s}", "all {low}")
            }
        });
        let words = v_flex()
            .children(tasks)
            .children(more(self.finished.len(), cx))
            .children(same.map(|s| muted(s, cx)));
        Some(Self::part(
            tag(t!("做完了", "Done"), Tone::Success, cx),
            words,
        ))
    }

    fn pr(r: &prs::Row, cx: &App) -> Option<impl IntoElement + use<>> {
        let (number, url) = (
            r.number.clone()?,
            match &r.act {
                prs::Act::Open(url) => url.clone(),
                _ => return None,
            },
        );
        Some(
            div()
                .id(SharedString::from(format!("away-pr-{number}")))
                .test_support()
                .cursor_pointer()
                .text_color(Tone::Series(0).hsla(cx))
                .tooltip(parts::whole(r.label()))
                .on_click(move |_, _, cx| cx.open_url(&url))
                .child(SharedString::from(format!("#{number}"))),
        )
    }

    fn going(&self, cx: &App) -> Option<gpui_kit::Div> {
        let all = &self.news.going;
        if all.is_empty() {
            return None;
        }
        let tasks = all.iter().take(SPELLED_OUT).map(|a| {
            let words = SharedString::from(a.words.clone());
            h_flex()
                .flex_wrap()
                .gap_x_2()
                .child(bold(&a.title))
                .child(words)
        });
        let until = t!(
            "出结果前不用你。",
            "Nothing for you to do until it is done."
        );
        let note = match &self.last_words {
            Some(w) => tf!(
                "你走之前说「{w}」。{until}",
                "Before you left you said “{w}”. {until}"
            ),
            None => until.to_owned(),
        };
        let words = v_flex()
            .children(tasks)
            .children(more(all.len(), cx))
            .child(muted(note, cx));
        Some(Self::part(
            tag(t!("还在做", "Running"), Tone::Running, cx),
            words,
        ))
    }

    /// Nothing Quoll said is lost: its messages of that time are one click away.
    fn what_quoll_said(&self, cx: &App) -> Option<AnyElement> {
        let label = match (self.open, self.folded) {
            (true, _) => t!("▾ 收起 Quoll 当时说的", "▾ Hide what Quoll said then").to_owned(),
            (false, 0) => return None,
            (false, n) => tf!("▸ Quoll 当时说的 {n} 条", "▸ What Quoll said then ({n})"),
        };
        let toggle = Arc::clone(&self.toggle);
        let button = unfold("away-said", label, cx).on_click(move |_, _, cx| toggle(cx));
        Some(h_flex().pb_1().child(button).into_any_element())
    }
}

impl CaptainPanel {
    pub(super) fn watch_away(cx: &mut Context<Self>) -> [Subscription; 2] {
        let back = cx.observe_global::<Here>(|this, cx| {
            this.sync_away(cx);
            cx.notify();
        });
        [back, cx.observe_global::<Latest>(|_, cx| cx.notify())]
    }

    /// Takes in what the store says now about the person's last absence.
    pub(super) fn sync_away(&mut self, cx: &mut Context<Self>) {
        let Some(away) = cx.try_global::<Here>().and_then(Here::away) else {
            return;
        };
        let span = (away.from, away.to);
        if self.absence.span != span {
            self.absence = Absence {
                span,
                ..Absence::default()
            };
            self.absence.told = away::told_done(&self.pages.joined());
        }
        let d = self.store.read(cx).data();
        self.absence.asked |= away::was_asked(d, span);
        let done = away::finished(d, span, &|id| kept::is_seen(id, cx));
        self.absence.done.extend(done);
        self.rows = None;
    }

    pub(super) fn read_absence(&mut self) {
        self.absence.told = away::told_done(&self.pages.joined());
    }

    /// Whether the chat leaves this message out, for the lines over it say it.
    pub(super) fn said_by_news(&self, line: &Line) -> bool {
        !self.absence.open && line.id != self.pr_list.message() && self.absence.repeats(line)
    }

    /// The lines, if there is anything to say and the newest messages show.
    pub(super) fn away_block(&self, rows: &[Row], cx: &Context<Self>) -> Option<Block> {
        let absence = &self.absence;
        if !absence.has_news() || self.place.visit.is_some() {
            return None;
        }
        let d = self.store.read(cx).data();
        let news = away::news(d, absence.span, &absence.done)?;
        let known = cx.try_global::<Latest>();
        let prs = |id: &str| known.map(|k| k.0.not_in(id)).unwrap_or_default();
        let finished = news.done.iter().map(|a| Finished {
            about: a.clone(),
            prs: prs(&a.id),
        });
        let before = |r: &&Row| r.line.at.is_some_and(|at| at <= absence.span.1);
        let me = cx.weak_entity();
        Some(Block {
            after: rows.iter().take_while(before).count(),
            span: absence.span,
            finished: finished.collect(),
            last_words: away::last_words(self.chat.iter().map(|(l, _)| l), absence.span),
            folded: (self.chat.iter())
                .filter(|(l, _)| self.said_by_news(l))
                .count(),
            open: absence.open,
            news,
            toggle: Arc::new(move |cx| {
                let _ = me.update(cx, |this, cx| {
                    this.absence.open = !this.absence.open;
                    this.rows = None;
                    cx.notify();
                });
            }),
        })
    }
}
